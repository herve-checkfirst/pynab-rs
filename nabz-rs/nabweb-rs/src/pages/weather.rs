//! Cards of the weather (pynab: nabweatherd/views.py) and of the air quality
//! (pynab: nabairqualityd/views.py), whose station is the closest to the place
//! of the weather.
//!
//! Places are searched on Météo-France (`?q=`): the autocompletion of the
//! card receives `[{"value", "text"}]` and sends `value` back as the
//! `location` field. Django put the Python `repr` of the place in `value`
//! and turned it back into JSON by replacing quotes, which broke on some
//! names; `value` is now the JSON of the place.

use std::collections::HashMap;
use std::sync::Arc;

use askama::Template;
use axum::Extension;
use axum::extract::{Form, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::{Map, Value, json};
use tokio_postgres::Client;

use crate::app::{App, AppError, html, json_error, json_ok};
use crate::auth::Session;
use crate::db;
use crate::http::json_limited;
use crate::i18n::{Lang, to_language};

/// Public token of the Météo-France application, the one of the library
/// meteofrance-api 1.4.0 used by Django (`meteofrance_api/const.py`).
const METEOFRANCE_TOKEN: &str = "__Wj7dVSTjV9YGu1guveLyDq0g7S7TfTjaHBTPTpO0kj8__";
const ANIMATIONS: [&str; 4] = ["weather_only", "rain_only", "weather_and_rain", "nothing"];
const FORECAST_DAYS: [&str; 2] = ["today", "tomorrow"];
const AIR_INDEXES: [&str; 2] = ["aqi", "pm25"];
const AIR_VISUALS: [&str; 3] = ["always", "alert", "nothing"];

/// A text column that may be NULL, as the card shows it: NULL is empty
/// (Django showed "None").
fn or_empty(value: Option<String>) -> String {
    value.unwrap_or_default()
}

/// The weather singleton, created with the defaults of the model.
pub async fn ensure_weather(db: &Client) -> Result<(), AppError> {
    db::singleton(
        db,
        "INSERT INTO nabweatherd_config (id, location, location_user_friendly, unit, \
         weather_animation_type, weather_frequency, next_performance_weather_vocal_flag, \
         weather_playtime_hour, weather_playtime_min) VALUES (1, \
         '{\"insee\": \"75056\", \"name\": \"Paris 14\", \"lat\": 48.8331, \"lon\": 2.3264, \
         \"country\": \"FR\", \"admin\": \"Île-de-France\", \"admin2\": \"75\", \
         \"postCode\": \"75014\"}', 'Paris 14 - Île-de-France (75) - FR', 1, \
         'weather_and_rain', 0, 0, 7, 0) ON CONFLICT (id) DO NOTHING",
    )
    .await?;
    Ok(())
}

/// A field of a place as text (absent or null: empty).
fn place_field(place: &Map<String, Value>, field: &str) -> String {
    match place.get(field) {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(text)) => text.clone(),
        Some(other) => other.to_string(),
    }
}

/// `str(Place)` of meteofrance-api: `Paris 14 - Île-de-France (75) - FR`,
/// or `Montréal - Quebec - CA` out of France. None without name or country.
pub fn place_name(place: &Map<String, Value>) -> Option<String> {
    let name = place_field(place, "name");
    let country = place_field(place, "country");
    if name.is_empty() || country.is_empty() {
        return None;
    }
    let admin = place_field(place, "admin");
    Some(if country == "FR" {
        format!(
            "{name} - {admin} ({}) - {country}",
            place_field(place, "admin2")
        )
    } else {
        format!("{name} - {admin} - {country}")
    })
}

struct WeatherConfig {
    location_user_friendly: String,
    unit: i32,
    weather_animation_type: String,
    weather_frequency: i32,
}

#[derive(Template)]
#[template(path = "nabweatherd/settings.html")]
struct WeatherSettings {
    lang: Lang,
    csrf_token: String,
    config: WeatherConfig,
    celsius_available: bool,
    farenheit_available: bool,
}

async fn render_weather(app: &App, session: &Session) -> Result<Response, AppError> {
    let db = app.db.client().await?;
    ensure_weather(&db).await?;
    let row = db
        .query_one(
            "SELECT location_user_friendly, unit, weather_animation_type, weather_frequency \
             FROM nabweatherd_config WHERE id = 1",
            &[],
        )
        .await?;
    let card = app.card(session).await?;
    let settings = WeatherSettings {
        lang: card.lang,
        csrf_token: card.csrf_token,
        config: WeatherConfig {
            location_user_friendly: or_empty(row.try_get(0)?),
            unit: row.try_get(1)?,
            // NULL: no animation, as nabz reads it (not a value of the list).
            weather_animation_type: row
                .try_get::<_, Option<String>>(2)?
                .unwrap_or_else(|| "nothing".to_owned()),
            weather_frequency: row.try_get(3)?,
        },
        celsius_available: true,
        // No recorded sound above 50 degrees, in French.
        farenheit_available: to_language(&card.locale) != "fr-fr",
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
        None => render_weather(&app, &session).await,
    }
}

/// `[{"value": <JSON of the place>, "text": <its name>}]`.
async fn search_places(app: &App, search: &str) -> Result<Vec<Value>, String> {
    let url = format!("{}/places", app.settings.meteofrance_url);
    let response = app
        .http
        .get(url)
        .query(&[("token", METEOFRANCE_TOKEN), ("q", search)])
        .send()
        .await
        .map_err(|_| "Météo-France unreachable".to_owned())?;
    if !response.status().is_success() {
        return Err(format!("Météo-France: HTTP {}", response.status().as_u16()));
    }
    let places: Vec<Value> = json_limited(response)
        .await
        .map_err(|error| format!("Météo-France: {error}"))?;
    Ok(places
        .iter()
        .filter_map(|place| {
            let object = place.as_object()?;
            Some(json!({"value": place.to_string(), "text": place_name(object)?}))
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
    let refused = |message: &str| Ok(json_error(StatusCode::BAD_REQUEST, message));
    if matches!(unit, Some(Err(_))) || matches!(frequency, Some(Err(_))) {
        return refused("unit, weather_frequency: numbers");
    }
    if animation.is_some_and(|animation| !ANIMATIONS.contains(&animation.as_str())) {
        return refused("weather_animation_type: unknown");
    }
    let db = app.db.client().await?;
    ensure_weather(&db).await?;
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
    app.privileged.reload("nabweatherd").await;
    render_weather(&app, &session).await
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
    let db = app.db.client().await?;
    ensure_weather(&db).await?;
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
    config: AirConfig,
    weather_city: String,
}

async fn ensure_air(db: &Client) -> Result<(), AppError> {
    db::singleton(
        db,
        "INSERT INTO nabairqualityd_config (id, index_airquality, visual_airquality) \
         VALUES (1, 'aqi', 'always') ON CONFLICT (id) DO NOTHING",
    )
    .await?;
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
    let weather_city = weather
        .as_ref()
        .and_then(Value::as_object)
        .map(|place| place_field(place, "name"))
        .unwrap_or_default();
    let card = app.card(session).await?;
    let settings = AirSettings {
        lang: card.lang,
        csrf_token: card.csrf_token,
        config: AirConfig {
            localisation: json_text(row.try_get(0)?),
            index_airquality: or_empty(row.try_get(1)?),
            visual_airquality: or_empty(row.try_get(2)?),
        },
        weather_city,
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
    let db = app.db.client().await?;
    ensure_air(&db).await?;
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

    fn object(value: Value) -> Map<String, Value> {
        value.as_object().cloned().unwrap_or_default()
    }

    #[test]
    fn place_names() {
        let paris = object(
            json!({"name": "Paris 14", "admin": "Île-de-France", "admin2": "75", "country": "FR"}),
        );
        assert_eq!(
            place_name(&paris).as_deref(),
            Some("Paris 14 - Île-de-France (75) - FR")
        );
        let montreal =
            object(json!({"name": "Montréal", "admin": "Quebec", "admin2": null, "country": "CA"}));
        assert_eq!(
            place_name(&montreal).as_deref(),
            Some("Montréal - Quebec - CA")
        );
        let lay =
            object(json!({"name": "L'Haÿ-les-Roses", "admin": "Île-de-France", "country": "FR"}));
        assert_eq!(
            place_name(&lay).as_deref(),
            Some("L'Haÿ-les-Roses - Île-de-France () - FR")
        );
        assert_eq!(place_name(&object(json!({"name": "x"}))), None);
    }

    /// A fake Météo-France: answers the search for "lay".
    async fn fake_meteofrance() -> anyhow::Result<String> {
        let places = get(|Query(query): Query<HashMap<String, String>>| async move {
            assert_eq!(
                query.get("token").map(String::as_str),
                Some(METEOFRANCE_TOKEN)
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

    /// An animation NULL (a base of pynab) is no animation, as nabz reads
    /// it: the card says the weather is off and selects « nothing ».
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn animation_nulle_resume_eteint() -> anyhow::Result<()> {
        let test = TestApp::with_database(|_| {}).await?;
        body_text(test.get("/nabweatherd/settings").await?).await?;
        let db = test.app.db.client().await?;
        db.execute(
            "UPDATE nabweatherd_config SET weather_animation_type = NULL, weather_frequency = 0",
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

    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn forecasts_and_air() -> anyhow::Result<()> {
        let test = TestApp::with_database(|_| {}).await?;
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
        let db = test.app.db.client().await?;
        let row = db
            .query_one("SELECT next_performance_type FROM nabweatherd_config", &[])
            .await?;
        assert_eq!(
            row.try_get::<_, Option<String>>(0)?.as_deref(),
            Some("tomorrow")
        );

        crate::db::set_locale(&db, "en_US").await?;
        let card = body_text(test.get("/nabairqualityd/settings").await?).await?;
        assert!(card.contains("Closest station to Paris 14."), "{card}");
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
