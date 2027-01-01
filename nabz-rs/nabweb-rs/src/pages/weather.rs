//! Cards of the weather (pynab: nabweatherd/views.py) and of the air quality
//! (pynab: nabairqualityd/views.py), whose station is the closest to the place
//! of the weather.
//!
//! Places are searched on Météo-France (`?q=`): the autocompletion of the
//! card receives `[{"value", "text"}]` and sends `value` back as the
//! `location` field. Django put the Python `repr` of the place in `value`
//! and turned it back into JSON by replacing quotes, which broke on some
//! names; `value` is now the JSON of the place. The search itself is shared
//! with nabz (the crate `meteofrance`).
//!
//! The rain within the hour (1.24): the card sums it up, asked of
//! Météo-France as it opens (not as it is saved: [`RainRead`]), and sets
//! how it is announced.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use askama::Template;
use axum::Extension;
use axum::extract::{Form, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use meteofrance::rain::Language;
use meteofrance::{coordinates, place_field, place_name};
use nabvoices::Tone;
use serde_json::{Value, json};
use tokio_postgres::Client;

use crate::app::{App, AppError, html, json_error, json_ok, page_lang, refused_asleep};
use crate::auth::Session;
use crate::db;
use crate::i18n::{Lang, interpolate, to_language};
use crate::pages::messages::{VoiceMaker, voice_maker};

const ANIMATIONS: [&str; 4] = ["weather_only", "rain_only", "weather_and_rain", "nothing"];
const FORECAST_DAYS: [&str; 2] = ["today", "tomorrow"];
const AIR_INDEXES: [&str; 2] = ["aqi", "pm25"];
const AIR_VISUALS: [&str; 3] = ["always", "alert", "nothing"];
/// How long before the rain it is announced (minutes), as the CHECK of
/// `nabweatherd_config.rain_ahead`.
const RAIN_AHEAD: [i32; 3] = [15, 30, 45];
/// The card waits this long at most for the rain within the hour: it opens
/// without it when Météo-France is slow.
const RAIN_WAIT: Duration = Duration::from_secs(5);
/// The card shows the rain within the hour read less than this long ago
/// (`App::rain`): opened again, or saved, it does not ask again.
const RAIN_KEPT_FOR: jiff::SignedDuration = jiff::SignedDuration::from_secs(60);

/// A text column that may be NULL, as the card shows it: NULL is empty
/// (Django showed "None").
fn or_empty(value: Option<String>) -> String {
    value.unwrap_or_default()
}

/// The weather singleton, created with the defaults of the database if absent.
pub async fn ensure_weather(db: &Client) -> Result<(), AppError> {
    db::singleton(db, "nabweatherd_config").await?;
    Ok(())
}

/// A town is chosen in the Weather row: its `location` has a latitude and
/// a longitude, as nabz reads it ([`coordinates`]). Without one, the rabbit
/// gives neither the weather nor the air quality (1.21).
fn town_chosen(location: Option<&Value>) -> bool {
    location.and_then(coordinates).is_some()
}

/// The name of the town of a Weather `location`, empty without one.
fn town_name(location: Option<&Value>) -> String {
    location
        .and_then(Value::as_object)
        .map(|place| place_field(place, "name"))
        .unwrap_or_default()
}

/// The town as the Weather card names it, in its summary and under
/// « Location in use »: `town` (its name), else "Town chosen" when one is
/// `chosen`, else "No town chosen".
fn town_label(lang: Lang, chosen: bool, town: &str) -> String {
    match (chosen, town) {
        (false, _) => lang.t("No town chosen"),
        (true, "") => lang.t("Town chosen"),
        (true, town) => town,
    }
    .to_owned()
}

/// [`town_chosen`], read in the database.
pub async fn town_chosen_in(db: &Client) -> Result<bool, AppError> {
    let location: Option<Value> = db
        .query_opt("SELECT location FROM nabweatherd_config WHERE id = 1", &[])
        .await?
        .map(|row| row.try_get(0))
        .transpose()?
        .flatten();
    Ok(town_chosen(location.as_ref()))
}

/// What "Tell the weather" (or the air quality) answers without a town:
/// the rabbit would only say that none is chosen.
const NO_TOWN: &str = "First choose your town in the Weather row of the Services page.";

/// Refused in words (409) without a town ([`NO_TOWN`]), as
/// [`refused_asleep`].
async fn refused_without_town(app: &App, db: &Client) -> Result<Option<Response>, AppError> {
    if town_chosen_in(db).await? {
        return Ok(None);
    }
    Ok(Some(json_error(
        StatusCode::CONFLICT,
        page_lang(app).await.t(NO_TOWN),
    )))
}

struct WeatherConfig {
    unit: i32,
    weather_animation_type: String,
    weather_frequency: i32,
    rain_aloud: bool,
    rain_ahead: i32,
}

/// How the card reads the rain within the hour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RainRead {
    /// The card opens: asked of Météo-France, unless read less than
    /// [`RAIN_KEPT_FOR`] ago.
    Asked,
    /// The card is saved: only what was read less than [`RAIN_KEPT_FOR`]
    /// ago, the saving never slowed down by Météo-France.
    Kept,
}

/// The rain within the hour as the card shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
enum RainShown {
    /// No town chosen: its settings greyed, the town to choose first.
    NoTown,
    /// A town out of metropolitan France: its settings greyed.
    NotHere,
    /// The hour to come, summed up ([`meteofrance::rain::Hour::summary`]).
    Summary(String),
    /// Météo-France does not answer: the settings kept open (the town is
    /// not known to be elsewhere).
    Silent,
    /// Not read (the card saved, nothing kept): the settings kept open.
    Unread,
}

impl RainShown {
    /// The rain within the hour may be announced: not greyed (no town, or
    /// out of metropolitan France).
    fn open(&self) -> bool {
        !matches!(self, RainShown::NoTown | RainShown::NotHere)
    }
}

/// The rain within the hour at the town of the card (`place`), read as
/// `read` says (asked for [`RAIN_WAIT`] at most), in the time zone of the
/// rabbit and in `language`.
async fn rain_shown(
    app: &App,
    place: Option<(f64, f64)>,
    language: Language,
    read: RainRead,
) -> RainShown {
    let Some(place) = place else {
        return RainShown::NoTown;
    };
    let now = jiff::Timestamp::now();
    let answer = match read {
        RainRead::Asked => {
            let api = &app.settings.meteofrance_url;
            let asked = app.rain.hour(&app.http, api, place, RAIN_KEPT_FOR, now);
            Some(
                tokio::time::timeout(RAIN_WAIT, asked)
                    .await
                    .unwrap_or(Err(meteofrance::Error::Unreachable)),
            )
        }
        RainRead::Kept => app.rain.peek(place, RAIN_KEPT_FOR, now).await,
    };
    match answer {
        Some(Ok(hour)) => {
            let zone = crate::dates::rabbit_zone(&app.settings.timezone_file);
            RainShown::Summary(hour.summary(now, &zone, language))
        }
        Some(Err(meteofrance::Error::NotHere)) => RainShown::NotHere,
        Some(Err(_)) => RainShown::Silent,
        None => RainShown::Unread,
    }
}

/// An option of « Warn of rain »: so many minutes before.
struct AheadOption {
    minutes: i32,
    label: String,
    selected: bool,
}

#[derive(Template)]
#[template(path = "nabweatherd/settings.html")]
struct WeatherSettings {
    lang: Lang,
    csrf_token: String,
    /// [`town_chosen`]: the summary, the tag, the alert and the note follow
    /// it (as in [`AirSettings`]).
    town_chosen: bool,
    /// [`town_label`] of the town: `location_user_friendly`, else the name
    /// of the place.
    town_label: String,
    /// A town chosen without a name: the note under « Location in use »
    /// says how to show it.
    town_nameless: bool,
    config: WeatherConfig,
    celsius_available: bool,
    farenheit_available: bool,
    /// The rain within the hour: its summary, else why not.
    rain: RainShown,
    /// The rain said aloud, its phrases not ready yet: who prepares them.
    sentence_maker: Option<VoiceMaker>,
}

impl WeatherSettings {
    /// What describes the switch « Announce the rain aloud »: the state of
    /// the rain, how it is told, the state of its phrases (the ids shown).
    fn rain_described_by(&self) -> String {
        let state = (self.rain != RainShown::Unread).then_some("weatherRainState");
        let voice = self.sentence_maker.is_some().then_some("weatherRainVoice");
        [state, Some("weatherRainHow"), voice]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// The options of « Warn of rain » ([`RAIN_AHEAD`]).
    fn rain_ahead_options(&self) -> Vec<AheadOption> {
        RAIN_AHEAD
            .iter()
            .map(|&minutes| AheadOption {
                minutes,
                label: interpolate(
                    self.lang.t("%(minutes)s minutes before"),
                    &[("minutes", &minutes.to_string())],
                ),
                selected: self.config.rain_ahead == minutes,
            })
            .collect()
    }
}

async fn render_weather(
    app: &App,
    session: &Session,
    read: RainRead,
) -> Result<Response, AppError> {
    let db = app.db.client().await?;
    ensure_weather(&db).await?;
    let row = db
        .query_one(
            "SELECT location_user_friendly, unit, weather_animation_type, weather_frequency, \
             location, rain_aloud, rain_ahead FROM nabweatherd_config WHERE id = 1",
            &[],
        )
        .await?;
    let location: Option<Value> = row.try_get(4)?;
    let mut town = or_empty(row.try_get(0)?);
    if town.is_empty() {
        town = town_name(location.as_ref());
    }
    let card = app.card(session).await?;
    let chosen = town_chosen(location.as_ref());
    let rain_aloud: bool = row.try_get(5)?;
    let language = Language::french(card.lang == Lang::French);
    let place = location.as_ref().and_then(coordinates);
    let rain = rain_shown(app, place, language, read).await;
    let phrases_ready = nabvoices::all_ready(
        &app.voices_dir(),
        &meteofrance::rain::phrases(language),
        Tone::Normal,
    );
    let sentence_maker = if rain.open() && rain_aloud && !phrases_ready {
        Some(voice_maker(app, &db).await?)
    } else {
        None
    };
    let settings = WeatherSettings {
        lang: card.lang,
        csrf_token: card.csrf_token,
        town_chosen: chosen,
        town_label: town_label(card.lang, chosen, &town),
        town_nameless: chosen && town.is_empty(),
        config: WeatherConfig {
            unit: row.try_get(1)?,
            // NULL: no animation, as nabz reads it (not a value of the list).
            weather_animation_type: row
                .try_get::<_, Option<String>>(2)?
                .unwrap_or_else(|| "nothing".to_owned()),
            weather_frequency: row.try_get(3)?,
            rain_aloud,
            rain_ahead: row.try_get(6)?,
        },
        celsius_available: true,
        // No recorded sound above 50 degrees, in French.
        farenheit_available: to_language(&card.locale) != "fr-fr",
        rain,
        sentence_maker,
    };
    html(&settings, &card.locale)
}

/// GET: the card; GET `?q=…`: places found by Météo-France.
pub async fn weather_settings(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Response, AppError> {
    match query.get("q") {
        Some(search) => Ok(match search_places(&app, search).await {
            Ok(places) => axum::Json(places).into_response(),
            Err(message) => json_error(StatusCode::BAD_GATEWAY, &message),
        }),
        None => render_weather(&app, &session, RainRead::Asked).await,
    }
}

/// `[{"value": <JSON of the place>, "text": <its name>}]`.
async fn search_places(app: &App, search: &str) -> Result<Vec<Value>, String> {
    let places = meteofrance::search_places(&app.http, &app.settings.meteofrance_url, search)
        .await
        .map_err(|error| error.to_string())?;
    Ok(places
        .into_iter()
        .filter_map(|place| {
            let text = place_name(&place)?;
            Some(json!({"value": Value::Object(place).to_string(), "text": text}))
        })
        .collect())
}

pub async fn weather_save(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let mut location = None;
    if let Some(value) = form.get("location").filter(|value| !value.is_empty()) {
        let place = serde_json::from_str::<Value>(value).ok();
        let named = place
            .as_ref()
            .and_then(Value::as_object)
            .and_then(place_name);
        match (place, named) {
            (Some(place), Some(name)) => location = Some((place, name)),
            // The error the card's script shows under the place.
            _ => {
                let body = json!({"status": "unknownLocationError", "message": "Unknown location"});
                return Ok((StatusCode::NOT_ACCEPTABLE, axum::Json(body)).into_response());
            }
        }
    }
    let number = |field: &str| form.get(field).map(|value| value.trim().parse::<i32>());
    let unit = number("unit");
    let frequency = number("weather_frequency");
    let animation = form.get("weather_animation_type");
    let rain_ahead = number("rain_ahead");
    let rain_aloud = match form.get("rain_aloud").map(String::as_str) {
        None => None,
        Some("true") => Some(true),
        Some("false") => Some(false),
        Some(_) => {
            return Ok(json_error(
                StatusCode::BAD_REQUEST,
                "rain_aloud: true or false",
            ));
        }
    };
    let refused = |message: &str| Ok(json_error(StatusCode::BAD_REQUEST, message));
    if matches!(unit, Some(Err(_))) || matches!(frequency, Some(Err(_))) {
        return refused("unit, weather_frequency: numbers");
    }
    if rain_ahead
        .as_ref()
        .is_some_and(|ahead| !ahead.as_ref().is_ok_and(|ahead| RAIN_AHEAD.contains(ahead)))
    {
        return refused("rain_ahead: 15, 30 or 45");
    }
    if animation.is_some_and(|animation| !ANIMATIONS.contains(&animation.as_str())) {
        return refused("weather_animation_type: unknown");
    }
    let db = app.db.client().await?;
    ensure_weather(&db).await?;
    if rain_aloud == Some(true) && !rain_may_be_aloud(&app, &db, location.as_ref()).await? {
        return refused("rain_aloud: no rain within the hour at this town");
    }
    if let Some((place, name)) = &location {
        db.execute(
            "UPDATE nabweatherd_config SET location = $1, location_user_friendly = $2 WHERE id = 1",
            &[place, name],
        )
        .await?;
    }
    if let Some(Ok(unit)) = unit {
        db.execute(
            "UPDATE nabweatherd_config SET unit = $1 WHERE id = 1",
            &[&unit],
        )
        .await?;
    }
    if let Some(Ok(frequency)) = frequency {
        db.execute(
            "UPDATE nabweatherd_config SET weather_frequency = $1 WHERE id = 1",
            &[&frequency],
        )
        .await?;
    }
    if let Some(animation) = animation {
        db.execute(
            "UPDATE nabweatherd_config SET weather_animation_type = $1 WHERE id = 1",
            &[animation],
        )
        .await?;
    }
    if let Some(aloud) = rain_aloud {
        db.execute(
            "UPDATE nabweatherd_config SET rain_aloud = $1 WHERE id = 1",
            &[&aloud],
        )
        .await?;
    }
    if let Some(Ok(ahead)) = rain_ahead {
        db.execute(
            "UPDATE nabweatherd_config SET rain_ahead = $1 WHERE id = 1",
            &[&ahead],
        )
        .await?;
    }
    app.privileged.reload("nabweatherd").await;
    render_weather(&app, &session, RainRead::Kept).await
}

/// The rain may be said aloud at the town of the card (the one `chosen`
/// now, else the one saved): a town is chosen, and Météo-France did not say
/// it has no rain within the hour there (the card greys the switch then; a
/// request sent all the same is refused).
async fn rain_may_be_aloud(
    app: &App,
    db: &Client,
    chosen: Option<&(Value, String)>,
) -> Result<bool, AppError> {
    let place = match chosen {
        Some((place, _)) => coordinates(place),
        None => db
            .query_one("SELECT location FROM nabweatherd_config WHERE id = 1", &[])
            .await?
            .try_get::<_, Option<Value>>(0)?
            .as_ref()
            .and_then(coordinates),
    };
    let Some(place) = place else {
        return Ok(false);
    };
    let kept = app
        .rain
        .peek(place, RAIN_KEPT_FOR, jiff::Timestamp::now())
        .await;
    Ok(kept != Some(Err(meteofrance::Error::NotHere)))
}

/// PUT `type=today|tomorrow`: the forecast now.
pub async fn weather_now(
    State(app): State<Arc<App>>,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let Some(day) = form
        .get("type")
        .filter(|day| FORECAST_DAYS.contains(&day.as_str()))
    else {
        return Ok(json_error(
            StatusCode::BAD_REQUEST,
            "type: today or tomorrow",
        ));
    };
    if let Some(refused) = refused_asleep(&app).await {
        return Ok(refused);
    }
    let db = app.db.client().await?;
    ensure_weather(&db).await?;
    if let Some(refused) = refused_without_town(&app, &db).await? {
        return Ok(refused);
    }
    db.execute(
        "UPDATE nabweatherd_config SET next_performance_date = now(), \
         next_performance_type = $1 WHERE id = 1",
        &[day],
    )
    .await?;
    app.privileged.reload("nabweatherd").await;
    Ok(json_ok(json!({})))
}

#[derive(Template)]
#[template(path = "nabweatherd/rfid-data.html")]
struct WeatherRfidData {
    lang: Lang,
    kind: &'static str,
}

/// Day of a weather tag: byte 2 tomorrow, else today.
fn forecast_day(data: &[u8]) -> &'static str {
    if data.first() == Some(&2) {
        "tomorrow"
    } else {
        "today"
    }
}

pub async fn weather_rfid_data(
    State(app): State<Arc<App>>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let locale = app.locale().await?;
    let data = query.get("data").map_or(&[][..], |data| data.as_bytes());
    let form = WeatherRfidData {
        lang: Lang::of_locale(&locale),
        kind: forecast_day(data),
    };
    html(&form, &locale)
}

pub async fn weather_rfid_serialize(Form(form): Form<HashMap<String, String>>) -> Response {
    match crate::pages::tags::chosen(&form, "type", &FORECAST_DAYS) {
        Ok("tomorrow") => axum::Json(json!({ "data": "\u{2}" })).into_response(),
        Ok(_) => axum::Json(json!({ "data": "\u{1}" })).into_response(),
        Err(refused) => refused.into_response(),
    }
}

struct AirConfig {
    localisation: String,
    index_airquality: String,
    visual_airquality: String,
}

#[derive(Template)]
#[template(path = "nabairqualityd/settings.html")]
struct AirSettings {
    lang: Lang,
    csrf_token: String,
    /// [`town_chosen`] in the Weather row (as in [`WeatherSettings`]).
    town_chosen: bool,
    config: AirConfig,
    /// The name of the town of the Weather row, empty without one.
    weather_town: String,
}

async fn ensure_air(db: &Client) -> Result<(), AppError> {
    db::singleton(db, "nabairqualityd_config").await?;
    Ok(())
}

/// A JSON column as the card shows it: a text as it is, NULL as empty
/// (Django showed "None": no station found yet).
fn json_text(value: Option<Value>) -> String {
    match value {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(text)) => text,
        Some(other) => other.to_string(),
    }
}

async fn render_air(app: &App, session: &Session) -> Result<Response, AppError> {
    let db = app.db.client().await?;
    ensure_air(&db).await?;
    ensure_weather(&db).await?;
    let row = db
        .query_one(
            "SELECT a.localisation, a.index_airquality, a.visual_airquality, w.location \
             FROM nabairqualityd_config a, nabweatherd_config w WHERE a.id = 1 AND w.id = 1",
            &[],
        )
        .await?;
    let weather: Option<Value> = row.try_get(3)?;
    let weather_town = town_name(weather.as_ref());
    let card = app.card(session).await?;
    let settings = AirSettings {
        lang: card.lang,
        csrf_token: card.csrf_token,
        town_chosen: town_chosen(weather.as_ref()),
        config: AirConfig {
            localisation: json_text(row.try_get(0)?),
            index_airquality: or_empty(row.try_get(1)?),
            visual_airquality: or_empty(row.try_get(2)?),
        },
        weather_town,
    };
    html(&settings, &card.locale)
}

pub async fn air_settings(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
) -> Result<Response, AppError> {
    render_air(&app, &session).await
}

pub async fn air_save(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let index = form.get("index_airquality");
    let visual = form.get("visual_airquality");
    if index.is_some_and(|index| !AIR_INDEXES.contains(&index.as_str()))
        || visual.is_some_and(|visual| !AIR_VISUALS.contains(&visual.as_str()))
    {
        return Ok(json_error(
            StatusCode::BAD_REQUEST,
            "index_airquality, visual_airquality: unknown",
        ));
    }
    let db = app.db.client().await?;
    ensure_air(&db).await?;
    if let Some(index) = index {
        db.execute(
            "UPDATE nabairqualityd_config SET index_airquality = $1 WHERE id = 1",
            &[index],
        )
        .await?;
    }
    if let Some(visual) = visual {
        db.execute(
            "UPDATE nabairqualityd_config SET visual_airquality = $1 WHERE id = 1",
            &[visual],
        )
        .await?;
    }
    app.privileged.reload("nabairqualityd").await;
    render_air(&app, &session).await
}

/// PUT: today's air quality now.
pub async fn air_now(State(app): State<Arc<App>>) -> Result<Response, AppError> {
    if let Some(refused) = refused_asleep(&app).await {
        return Ok(refused);
    }
    let db = app.db.client().await?;
    ensure_air(&db).await?;
    if let Some(refused) = refused_without_town(&app, &db).await? {
        return Ok(refused);
    }
    db.execute(
        "UPDATE nabairqualityd_config SET next_performance_date = now(), \
         next_performance_type = 'today' WHERE id = 1",
        &[],
    )
    .await?;
    app.privileged.reload("nabairqualityd").await;
    Ok(json_ok(json!({})))
}

#[derive(Template)]
#[template(path = "nabairqualityd/rfid-data.html")]
struct AirRfidData {
    lang: Lang,
}

pub async fn air_rfid_data(State(app): State<Arc<App>>) -> Result<Response, AppError> {
    let locale = app.locale().await?;
    html(
        &AirRfidData {
            lang: Lang::of_locale(&locale),
        },
        &locale,
    )
}

pub async fn air_rfid_serialize() -> axum::Json<Value> {
    axum::Json(json!({ "data": "NO_DATA" }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{TestApp, body_json, body_text};
    use crate::http::tests::serve;
    use axum::routing::get;

    /// A fake Météo-France: answers the search for "lay".
    async fn fake_meteofrance() -> anyhow::Result<String> {
        let places = get(|Query(query): Query<HashMap<String, String>>| async move {
            assert_eq!(
                query.get("token").map(String::as_str),
                Some(meteofrance::TOKEN)
            );
            axum::Json(json!([
                {"insee": "94038", "name": "L'Haÿ-les-Roses", "lat": 48.78, "lon": 2.34,
                 "country": "FR", "admin": "Île-de-France", "admin2": "94", "postCode": null},
                "not a place"
            ]))
        });
        let address = serve(axum::Router::new().route("/places", places)).await?;
        Ok(format!("http://{address}"))
    }

    /// Brest: dry; Geneva: out of metropolitan France; Nantes: Météo-France
    /// down ([`fake_rain`]).
    const BREST: (f64, f64) = (48.39, -4.49);
    const GENEVA: (f64, f64) = (46.2, 6.14);
    const NANTES: (f64, f64) = (47.22, -1.55);

    /// A fake Météo-France: its rain within the hour by the latitude asked
    /// (the places above).
    async fn fake_rain() -> anyhow::Result<String> {
        let rain = get(|Query(query): Query<HashMap<String, String>>| async move {
            let now = jiff::Timestamp::now().as_second();
            let forecast: Vec<Value> = (0..9)
                .map(|slot| json!({"dt": now + slot * 300, "rain": 1, "desc": "Temps sec"}))
                .collect();
            let dry = json!({"position": {"rain_product_available": 1}, "forecast": forecast});
            match query.get("lat").map(String::as_str) {
                Some("46.2") => (StatusCode::BAD_REQUEST, axum::Json(json!({}))),
                Some("47.22") => (StatusCode::SERVICE_UNAVAILABLE, axum::Json(json!({}))),
                _ => (StatusCode::OK, axum::Json(dry)),
            }
        });
        let address = serve(axum::Router::new().route("/rain", rain)).await?;
        Ok(format!("http://{address}"))
    }

    /// The rain within the hour in the language of the rabbit; greyed
    /// without a town or out of metropolitan France; said when
    /// Météo-France does not answer (the settings left open); only what was
    /// read once the card is saved.
    #[tokio::test]
    async fn rain_within_the_hour_shown() -> anyhow::Result<()> {
        let fake = fake_rain().await?;
        let test = TestApp::new(|settings| settings.meteofrance_url = fake)?;
        let shown = |place, language, read| rain_shown(&test.app, place, language, read);
        // Saved before anything was read: nothing shown, nothing asked.
        assert_eq!(
            shown(Some(BREST), Language::French, RainRead::Kept).await,
            RainShown::Unread
        );
        for read in [RainRead::Asked, RainRead::Kept] {
            assert_eq!(
                shown(Some(BREST), Language::French, read).await,
                RainShown::Summary("Pas de pluie prévue.".to_owned()),
                "{read:?}"
            );
        }
        assert_eq!(
            shown(Some(BREST), Language::English, RainRead::Kept).await,
            RainShown::Summary("No rain expected.".to_owned())
        );
        assert_eq!(
            shown(None, Language::French, RainRead::Asked).await,
            RainShown::NoTown
        );
        assert_eq!(
            shown(Some(GENEVA), Language::French, RainRead::Asked).await,
            RainShown::NotHere
        );
        assert_eq!(
            shown(Some(GENEVA), Language::French, RainRead::Kept).await,
            RainShown::NotHere
        );
        assert_eq!(
            shown(Some(NANTES), Language::French, RainRead::Asked).await,
            RainShown::Silent
        );
        assert_eq!(
            shown(Some(NANTES), Language::French, RainRead::Kept).await,
            RainShown::Unread
        );
        assert!(RainShown::Silent.open() && RainShown::Unread.open());
        assert!(!RainShown::NoTown.open() && !RainShown::NotHere.open());
        Ok(())
    }

    /// The rain announced aloud and how long before, saved; only 15, 30
    /// or 45 minutes, true or false; refused and greyed without a town or
    /// out of France, each said for what it is.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn rain_settings_saved() -> anyhow::Result<()> {
        let fake = fake_rain().await?;
        let test = TestApp::with_database(|settings| settings.meteofrance_url = fake).await?;
        let db = test.app.db.client().await?;
        let save = |fields: &'static [(&'static str, &'static str)]| {
            test.post_form("/nabweatherd/settings", fields)
        };
        let at = |(lat, lon): (f64, f64)| {
            format!(
                "UPDATE nabweatherd_config SET location = \
                 '{{\"name\": \"Ville\", \"lat\": {lat}, \"lon\": {lon}}}'"
            )
        };
        // No town: greyed, the town asked for; refused.
        let card = body_text(test.get("/nabweatherd/settings").await?).await?;
        assert!(
            card.contains("<fieldset class=\"bare\" disabled>"),
            "{card}"
        );
        assert!(card.contains("Choisissez d&#39;abord une ville."), "{card}");
        assert!(!card.contains("hors de France"), "{card}");
        let refused = save(&[("rain_aloud", "true")]).await?;
        assert_eq!(refused.status(), StatusCode::BAD_REQUEST);
        // Geneva: out of France, said so; refused.
        db.execute(&at(GENEVA), &[]).await?;
        let card = body_text(test.get("/nabweatherd/settings").await?).await?;
        assert!(
            card.contains("<fieldset class=\"bare\" disabled>"),
            "{card}"
        );
        assert!(
            card.contains("Pas disponible hors de France métropolitaine"),
            "{card}"
        );
        let refused = save(&[("rain_aloud", "true")]).await?;
        assert_eq!(refused.status(), StatusCode::BAD_REQUEST);
        // Brest: the hour to come, saved.
        db.execute(&at(BREST), &[]).await?;
        let card = body_text(test.get("/nabweatherd/settings").await?).await?;
        assert!(
            card.contains("<dt>Dans l&#39;heure</dt><dd class=\"text\">Pas de pluie prévue.</dd>"),
            "{card}"
        );
        assert!(card.contains("<fieldset class=\"bare\">"), "{card}");
        let card = body_text(save(&[("rain_aloud", "true"), ("rain_ahead", "30")]).await?).await?;
        assert!(
            card.contains("name=\"rain_aloud\" data-bool checked"),
            "{card}"
        );
        assert!(
            card.contains("<option value=\"30\" selected>30 minutes avant"),
            "{card}"
        );
        // Saved: the hour read a moment ago, not asked again.
        assert!(card.contains("Pas de pluie prévue."), "{card}");
        let row = db
            .query_one("SELECT rain_aloud, rain_ahead FROM nabweatherd_config", &[])
            .await?;
        assert!(row.try_get::<_, bool>(0)?);
        assert_eq!(row.try_get::<_, i32>(1)?, 30);
        for ahead in ["20", "", "trente"] {
            let refused = test
                .post_form("/nabweatherd/settings", &[("rain_ahead", ahead)])
                .await?;
            assert_eq!(refused.status(), StatusCode::BAD_REQUEST, "{ahead:?}");
        }
        for aloud in ["yes", "", "1"] {
            let refused = test
                .post_form("/nabweatherd/settings", &[("rain_aloud", aloud)])
                .await?;
            assert_eq!(refused.status(), StatusCode::BAD_REQUEST, "{aloud:?}");
        }
        let off = save(&[("rain_aloud", "false")]).await?;
        assert_eq!(off.status(), StatusCode::OK);
        let row = db
            .query_one("SELECT rain_aloud, rain_ahead FROM nabweatherd_config", &[])
            .await?;
        assert!(!row.try_get::<_, bool>(0)?);
        assert_eq!(row.try_get::<_, i32>(1)?, 30);
        Ok(())
    }

    /// A redirection of Météo-France is not followed: the token, in the
    /// address, never goes to the address it names.
    #[tokio::test]
    async fn search_does_not_follow_redirections() -> anyhow::Result<()> {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let visits = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&visits);
        let elsewhere = get(move || async move {
            counted.fetch_add(1, Ordering::SeqCst);
            axum::Json(json!([]))
        });
        let elsewhere = serve(axum::Router::new().route("/places", elsewhere)).await?;
        let moved = get(move || async move {
            axum::response::Redirect::temporary(&format!("http://{elsewhere}/places"))
        });
        let meteofrance = format!(
            "http://{}",
            serve(axum::Router::new().route("/places", moved)).await?
        );
        let test = TestApp::new(|settings| settings.meteofrance_url = meteofrance)?;
        assert!(search_places(&test.app, "lay").await.is_err());
        assert_eq!(visits.load(Ordering::SeqCst), 0);
        Ok(())
    }

    /// An animation NULL (a base of pynab) is no animation, as nabz reads
    /// it: with a town, the card says the weather is off and selects
    /// « nothing ».
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn animation_nulle_resume_eteint() -> anyhow::Result<()> {
        let test = TestApp::with_database(|_| {}).await?;
        body_text(test.get("/nabweatherd/settings").await?).await?;
        let db = test.app.db.client().await?;
        db.execute(
            "UPDATE nabweatherd_config SET weather_animation_type = NULL, weather_frequency = 0, \
             location = '{\"name\": \"Brest\", \"lat\": 48.39, \"lon\": -4.49}'",
            &[],
        )
        .await?;
        let card = body_text(test.get("/nabweatherd/settings").await?).await?;
        assert!(
            card.contains("<option value=\"nothing\" selected>"),
            "{card}"
        );
        assert!(card.contains("<span class=\"tag\">arrêté</span>"), "{card}");
        Ok(())
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn search_and_save_a_place() -> anyhow::Result<()> {
        let meteofrance = fake_meteofrance().await?;
        let test =
            TestApp::with_database(|settings| settings.meteofrance_url = meteofrance).await?;
        let found = body_json(test.get("/nabweatherd/settings?q=lay").await?).await?;
        let place = &found[0];
        assert_eq!(place["text"], "L'Haÿ-les-Roses - Île-de-France (94) - FR");
        assert_eq!(found.as_array().map(Vec::len), Some(1));
        let value = place["value"].as_str().unwrap_or_default();

        let fields = [
            ("location", value),
            ("unit", "2"),
            ("weather_frequency", "3"),
            ("weather_animation_type", "rain_only"),
        ];
        let card = body_text(test.post_form("/nabweatherd/settings", &fields).await?).await?;
        // The town chosen: the card no longer asks for it.
        assert!(!card.contains("alert warn"), "{card}");
        assert!(
            card.contains("<p class=\"note\">L&#39;Haÿ-les-Roses - Île-de-France (94) - FR</p>"),
            "{card}"
        );
        assert!(
            card.contains("<option value=\"rain_only\" selected>"),
            "{card}"
        );
        let db = test.app.db.client().await?;
        let row = db
            .query_one("SELECT location, unit FROM nabweatherd_config", &[])
            .await?;
        let location: Value = row.try_get(0)?;
        assert_eq!(location["lat"], json!(48.78));
        assert_eq!(row.try_get::<_, i32>(1)?, 2);

        let unknown = test
            .post_form("/nabweatherd/settings", &[("location", "{'name': 'x'}")])
            .await?;
        assert_eq!(unknown.status(), StatusCode::NOT_ACCEPTABLE);
        assert_eq!(body_json(unknown).await?["status"], "unknownLocationError");
        let bad = test
            .post_form("/nabweatherd/settings", &[("unit", "kelvin")])
            .await?;
        assert_eq!(bad.status(), StatusCode::BAD_REQUEST);
        Ok(())
    }

    /// Both cards and the Rabbit page follow [`town_chosen`]: a town to
    /// choose without coordinates (none, a name alone, a JSON null).
    async fn asks_for_a_town(test: &TestApp) -> anyhow::Result<()> {
        let weather = body_text(test.get("/nabweatherd/settings").await?).await?;
        let asked = "<p class=\"alert warn\">Choose your town so that the rabbit can give the \
                     weather.</p>";
        assert!(weather.contains(asked), "{weather}");
        assert!(weather.contains("<span class=\"tag warn\">town to choose</span>"));
        assert!(
            weather.contains("<span class=\"summary-text\">No town chosen</span>"),
            "{weather}"
        );
        assert!(
            weather.contains("<p class=\"note\">No town chosen</p>"),
            "{weather}"
        );
        let card = body_text(test.get("/nabairqualityd/settings").await?).await?;
        let asked = "<p class=\"alert warn\">Choose your town in the <a \
                     href=\"/services/#nabweatherd\">Weather row</a> so that the rabbit can give \
                     the air quality.</p>";
        assert!(card.contains(asked), "{card}");
        assert!(card.contains("<span class=\"summary-text\">No town chosen</span>"));
        assert!(card.contains("<span class=\"tag warn\">town to choose</span>"));
        assert!(
            card.contains(
                "Closest station to the town of the <a href=\"/services/#nabweatherd\">Weather \
                 row</a>."
            ),
            "{card}"
        );
        let home = body_text(test.get("/").await?).await?;
        assert!(
            home.contains("<a class=\"btn\" href=\"/services/#nabweatherd\">Choose the town</a>"),
            "{home}"
        );
        assert!(!home.contains("Tell the weather"), "{home}");
        // Tell the weather or the air quality: refused in words, nothing
        // written.
        for (uri, body) in [
            ("/nabweatherd/settings", "type=today"),
            ("/nabairqualityd/settings", ""),
        ] {
            let request = test
                .request("PUT", uri)?
                .header("content-type", "application/x-www-form-urlencoded")
                .body(axum::body::Body::from(body))?;
            let refused = test.send(request).await?;
            assert_eq!(refused.status(), StatusCode::CONFLICT, "{uri}");
            assert_eq!(
                body_json(refused).await?["message"],
                "First choose your town in the Weather row of the Services page.",
                "{uri}"
            );
        }
        let db = test.app.db.client().await?;
        let row = db
            .query_one(
                "SELECT w.next_performance_type, a.next_performance_type \
                 FROM nabweatherd_config w, nabairqualityd_config a",
                &[],
            )
            .await?;
        assert_eq!(row.try_get::<_, Option<String>>(0)?, None);
        assert_eq!(row.try_get::<_, Option<String>>(1)?, None);
        Ok(())
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn forecasts_and_air() -> anyhow::Result<()> {
        let test = TestApp::with_database(|_| {}).await?;
        let db = test.app.db.client().await?;
        crate::db::set_locale(&db, "en_US").await?;
        // A new rabbit: no town (1.21); nor with a name alone, nor null.
        asks_for_a_town(&test).await?;
        for location in [r#"{"name": "X"}"#, "null"] {
            db.execute(
                "UPDATE nabweatherd_config SET location = $1::text::jsonb, \
                 location_user_friendly = 'X - FR'",
                &[&location],
            )
            .await?;
            asks_for_a_town(&test).await?;
        }

        db.execute(
            "UPDATE nabweatherd_config SET location = '{\"name\": \"Paris 14\", \
             \"lat\": 48.8331, \"lon\": 2.3264}', \
             location_user_friendly = 'Paris 14 - Île-de-France (75) - FR'",
            &[],
        )
        .await?;
        let put = |body: &'static str| -> anyhow::Result<axum::extract::Request> {
            Ok(test
                .request("PUT", "/nabweatherd/settings")?
                .header("content-type", "application/x-www-form-urlencoded")
                .body(axum::body::Body::from(body))?)
        };
        assert_eq!(
            body_json(test.send(put("type=tomorrow")?).await?).await?,
            json!({"status": "ok"})
        );
        assert_eq!(
            test.send(put("type=yesterday")?).await?.status(),
            StatusCode::BAD_REQUEST
        );
        let row = db
            .query_one("SELECT next_performance_type FROM nabweatherd_config", &[])
            .await?;
        assert_eq!(
            row.try_get::<_, Option<String>>(0)?.as_deref(),
            Some("tomorrow")
        );
        let air = test
            .request("PUT", "/nabairqualityd/settings")?
            .body(axum::body::Body::empty())?;
        assert_eq!(
            body_json(test.send(air).await?).await?,
            json!({"status": "ok"})
        );
        let home = body_text(test.get("/").await?).await?;
        assert!(home.contains("Tell the weather"), "{home}");
        assert!(!home.contains("Choose the town"), "{home}");
        let weather = body_text(test.get("/nabweatherd/settings").await?).await?;
        assert!(!weather.contains("alert warn"), "{weather}");
        assert!(!weather.contains("town to choose"), "{weather}");
        let summary = |town: &str| format!("<span class=\"summary-text\">{town}</span>");
        assert!(
            weather.contains(&summary("Paris 14 - Île-de-France (75) - FR")),
            "{weather}"
        );
        // A town without its full name: the name of the place, else said in
        // words, never an empty summary.
        for (location, shown) in [
            (
                r#"{"name": "Paris 14", "lat": 48.8331, "lon": 2.3264}"#,
                "Paris 14",
            ),
            (r#"{"lat": 48.8331, "lon": 2.3264}"#, "Town chosen"),
        ] {
            let note = if shown == "Town chosen" {
                "A town is chosen, without its name: search for it below to show it."
            } else {
                shown
            };
            db.execute(
                "UPDATE nabweatherd_config SET location = $1::text::jsonb, \
                 location_user_friendly = ''",
                &[&location],
            )
            .await?;
            let weather = body_text(test.get("/nabweatherd/settings").await?).await?;
            assert!(weather.contains(&summary(shown)), "{weather}");
            assert!(
                weather.contains(&format!("<p class=\"note\">{note}</p>")),
                "{weather}"
            );
        }
        db.execute(
            "UPDATE nabweatherd_config SET location = '{\"name\": \"Paris 14\", \
             \"lat\": 48.8331, \"lon\": 2.3264}'",
            &[],
        )
        .await?;
        let card = body_text(test.get("/nabairqualityd/settings").await?).await?;
        assert!(card.contains("Closest station to Paris 14."), "{card}");
        assert!(!card.contains("alert warn"), "{card}");
        assert!(card.contains("<span class=\"tag ok\">on</span>"), "{card}");
        // No station yet: said in words, never Python's None.
        assert!(card.contains("<span class=\"data\">—</span>"), "{card}");
        assert!(card.contains("No measurement yet"), "{card}");
        assert!(!card.contains("None"), "{card}");
        db.execute(
            "UPDATE nabairqualityd_config SET localisation = '\"Paris\"'",
            &[],
        )
        .await?;
        let card = body_text(
            test.post_form("/nabairqualityd/settings", &[("index_airquality", "pm25")])
                .await?,
        )
        .await?;
        assert!(card.contains("<span class=\"data\">Paris</span>"), "{card}");
        assert!(card.contains("<option value=\"pm25\" selected>"), "{card}");
        let tag = body_text(test.get("/nabweatherd/rfid-data?data=%02").await?).await?;
        assert!(tag.contains("value=\"tomorrow\" checked"), "{tag}");
        let data = test.post_form("/nabairqualityd/rfid-data", &[]).await?;
        assert_eq!(body_json(data).await?, json!({"data": "NO_DATA"}));
        Ok(())
    }
}
