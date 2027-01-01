//! The weather of elsewhere, a given day: « quelle est la météo à Moscou
//! dimanche » is answered « Moscou (Russie), dimanche 13 décembre : neige
//! faible, de −8 à −3 °C. », in writing at once, with a text to say for
//! the message server's voice.
//!
//! [`parse`] reads the question (its place and its day), [`rabbit`] the
//! rabbit's own place and language, [`WeatherQueries::answer`] looks for
//! the place on Météo-France and reads its forecast of that day. `/meteo`
//! alone, which the rabbit says with its own sounds, does not come here.
//!
//! Météo-France is asked sparingly: the places found are kept a day, and
//! at most 10 questions an hour reach it.

mod countries;
mod dates;
mod exonyms;
mod parse;

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use jiff::Span;
use jiff::civil::Date;
use serde_json::{Map, Value};
use tokio::time::Instant;
use tokio_postgres::Client;

pub use countries::{country_codes, country_name};
pub use dates::{When, find_day, weekday};
use exonyms::{Exonym, exonym};
pub use parse::{Query, fold, parse};

use crate::services::info::weather::{DayForecast, FAHRENHEIT, forecast_days, french_sky};

/// The furthest day asked, from today: Météo-France forecasts about 15
/// days, but past 9 it is a guess.
pub const MAX_DAYS_AHEAD: i64 = 9;
/// At most this many questions reach Météo-France in an hour.
pub const MAX_PER_HOUR: usize = 10;
const HOUR: Duration = Duration::from_secs(3600);
/// A place found is kept a day.
const PLACE_KEPT: Duration = Duration::from_secs(24 * 3600);
/// At most this many places kept (the oldest goes first).
const MAX_PLACES_KEPT: usize = 64;
/// Longest name of a place looked for.
const MAX_PLACE_CHARS: usize = 80;
/// Places proposed when the one asked is not found.
const SUGGESTIONS: usize = 3;

/// The language of the answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Lang {
    #[default]
    French,
    English,
}

impl Lang {
    /// The language of a locale of the rabbit (`nabd_config.locale`,
    /// "fr_FR", "en_US"…): French for French, English for the others, as
    /// its prepared voices (`nabvoices::is_french`).
    pub fn of_locale(locale: &str) -> Self {
        if nabvoices::is_french(locale) {
            Lang::French
        } else {
            Lang::English
        }
    }
}

/// A place of Météo-France.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    /// As Météo-France names it: often in English out of France ("Moscow").
    pub name: String,
    /// ISO 3166-1 code ("RU").
    pub country: String,
    /// The department, in France ("17"), else empty.
    pub admin2: String,
    pub lat: f64,
    pub lon: f64,
}

impl Place {
    /// A place as Météo-France gives it (also `nabweatherd_config.location`).
    pub fn of_meteofrance(place: &Map<String, Value>) -> Option<Self> {
        let name = meteofrance::place_field(place, "name");
        let country = meteofrance::place_field(place, "country");
        if name.is_empty() || country.is_empty() {
            return None;
        }
        Some(Place {
            name,
            country,
            admin2: meteofrance::place_field(place, "admin2"),
            lat: place.get("lat")?.as_f64()?,
            lon: place.get("lon")?.as_f64()?,
        })
    }

    /// What is said after the name: « Russie », « France, 17 ».
    fn country_shown(&self, lang: Lang) -> String {
        let country = country_name(&self.country, lang);
        if self.country == "FR" && !self.admin2.is_empty() {
            format!("{country}, {}", self.admin2)
        } else {
            country.to_owned()
        }
    }
}

/// The rabbit's own settings that an answer needs.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Rabbit {
    pub lang: Lang,
    /// The place of the Weather line of the Services page, if chosen.
    pub place: Option<Place>,
    pub fahrenheit: bool,
}

impl Rabbit {
    /// The code of the rabbit's country: of its place, else France. A place
    /// of that country is preferred among those of the same name.
    pub fn home(&self) -> &str {
        self.place
            .as_ref()
            .map_or("FR", |place| place.country.as_str())
    }
}

/// The rabbit's language (`nabd_config.locale`), place and unit
/// (`nabweatherd_config`); what cannot be read keeps its default (French,
/// no place, Celsius).
pub async fn rabbit(db: &Client) -> Rabbit {
    let mut rabbit = Rabbit::default();
    let read = async {
        rabbit.lang = Lang::of_locale(&crate::db::locale(db).await?);
        if let Some(row) = db
            .query_opt(
                "SELECT location, unit FROM nabweatherd_config WHERE id = 1",
                &[],
            )
            .await?
        {
            let location: Option<Value> = row.try_get(0)?;
            rabbit.place = location
                .as_ref()
                .and_then(Value::as_object)
                .and_then(Place::of_meteofrance);
            rabbit.fahrenheit = row.try_get::<_, i32>(1)? == FAHRENHEIT;
        }
        Ok::<_, tokio_postgres::Error>(())
    };
    if let Err(error) = read.await {
        tracing::warn!(%error, "reading the settings of the weather of elsewhere");
    }
    rabbit
}

/// An answer: to write at once, and to say when there is a forecast
/// (written for the voice: « moins 8 degrés », no symbol).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    pub text: String,
    pub spoken: Option<String>,
}

impl Answer {
    fn written(text: String) -> Self {
        Answer { text, spoken: None }
    }
}

/// What a search of a place gave.
#[derive(Debug, Clone, PartialEq)]
enum Lookup {
    Found(Found),
    /// Not found: the closest names (perhaps none).
    Close(Vec<Place>),
}

/// A place found for the name written.
#[derive(Debug, Clone, PartialEq)]
struct Found {
    place: Place,
    /// Found by its French name (« Londres »): shown by that name.
    exonym: Option<&'static Exonym>,
    /// The code of another country where the name written may mean a place
    /// too (« Rome »: the one of Italy is chosen, there is one in the United
    /// States): the answer offers it.
    elsewhere: Option<String>,
}

/// Why no forecast could be asked.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Trouble {
    /// Too many questions this hour: how long until the next one may be.
    Busy(Duration),
    MeteoFrance(meteofrance::Error),
}

impl From<meteofrance::Error> for Trouble {
    fn from(error: meteofrance::Error) -> Self {
        Trouble::MeteoFrance(error)
    }
}

/// The name a place is shown by, and Météo-France's when it differs (« Aix-
/// la-Chapelle (Aachen, Allemagne) »).
#[derive(Debug, Clone, PartialEq)]
struct Shown {
    name: String,
    meteofrance: Option<String>,
}

#[derive(Debug, Default)]
struct State {
    /// By folded name: when searched, and what was found.
    places: HashMap<String, (Instant, Lookup)>,
    /// The questions that reached Météo-France in the last hour.
    asked: VecDeque<Instant>,
}

/// The questions about the weather of elsewhere: one for the rabbit (the
/// limit of 10 an hour is the rabbit's, whoever asks).
#[derive(Debug)]
pub struct WeatherQueries {
    http: reqwest::Client,
    api: String,
    state: Mutex<State>,
    /// The rain within the hour of the rabbit's town, shared with the
    /// Weather service ([`WeatherQueries::rain_kept`]).
    rain: Arc<meteofrance::rain::Kept>,
}

/// `/pluie` answers with the rain within the hour read less than this long
/// ago (by the Weather service, or by an earlier `/pluie`).
const RAIN_KEPT_FOR: jiff::SignedDuration = jiff::SignedDuration::from_mins(10);

impl WeatherQueries {
    pub fn new() -> reqwest::Result<Self> {
        Self::with_api(meteofrance::API)
    }

    /// With another address of Météo-France (a fake one in the tests).
    fn with_api(api: &str) -> reqwest::Result<Self> {
        Ok(WeatherQueries {
            http: meteofrance::client()?,
            api: api.to_owned(),
            state: Mutex::default(),
            rain: Arc::default(),
        })
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The rain within the hour at `place` now: the one read less than
    /// [`RAIN_KEPT_FOR`] ago, else asked with the client of the questions,
    /// outside their limit of 10 an hour (`/pluie` asks of the rabbit's own
    /// town only).
    pub async fn rain(
        &self,
        place: (f64, f64),
    ) -> Result<meteofrance::rain::Hour, meteofrance::Error> {
        let now = jiff::Timestamp::now();
        self.rain
            .hour(&self.http, &self.api, place, RAIN_KEPT_FOR, now)
            .await
    }

    /// Where the Weather service keeps the rain within the hour it reads.
    pub fn rain_kept(&self) -> Arc<meteofrance::rain::Kept> {
        Arc::clone(&self.rain)
    }

    /// The answer to `query`, for this rabbit, `today` being its date.
    /// Never fails: a problem is answered in words.
    pub async fn answer(&self, query: &Query, rabbit: &Rabbit, today: Date) -> Answer {
        let lang = rabbit.lang;
        let When::On(date) = query.when else {
            return Answer::written(text(
                lang,
                "Cette date n'existe pas.",
                "There is no such date.",
            ));
        };
        if date < today {
            return Answer::written(past(lang));
        }
        let last = today
            .checked_add(Span::new().days(MAX_DAYS_AHEAD))
            .unwrap_or(today);
        if date > last {
            return Answer::written(too_far(lang, last));
        }
        if query
            .place
            .as_ref()
            .is_some_and(|place| place.chars().count() > MAX_PLACE_CHARS)
        {
            return Answer::written(text(
                lang,
                "Ce nom de ville est trop long.",
                "This city name is too long.",
            ));
        }
        // One turn of the hour a question, taken at its first request to
        // Météo-France: none for a place already known and not found, nor
        // without a place.
        let mut turn_taken = false;
        let (place, shown, other) = match &query.place {
            None => match &rabbit.place {
                Some(place) => (
                    place.clone(),
                    Shown {
                        name: place.name.clone(),
                        meteofrance: None,
                    },
                    None,
                ),
                None => return Answer::written(no_place(lang)),
            },
            Some(written) => match self.lookup(written, rabbit.home(), &mut turn_taken).await {
                Ok((name, Lookup::Found(found))) => {
                    let other = found
                        .elsewhere
                        .as_deref()
                        .map(|country| other_country(lang, &name, country));
                    let shown = shown(&name, &found);
                    (found.place, shown, other)
                }
                Ok((_, Lookup::Close(places))) => {
                    return Answer::written(not_found(lang, written, &places, date, today));
                }
                Err(trouble) => return Answer::written(trouble_text(lang, trouble)),
            },
        };
        if let Err(trouble) = self.turn(&mut turn_taken) {
            return Answer::written(trouble_text(lang, trouble));
        }
        let days = match forecast_days(&self.http, &self.api, (place.lat, place.lon)).await {
            Ok(days) => days,
            Err(error) => return Answer::written(unavailable(lang, error)),
        };
        let known = |day: &&DayForecast| day.min.is_some() && day.max.is_some();
        match days.iter().find(|day| day.date == date).filter(known) {
            Some(day) => {
                let mut answer = forecast(lang, rabbit.fahrenheit, &shown, &place, day);
                if let Some(other) = other {
                    answer.text =
                        format!("{}\n{other}{}", answer.text, day_hint(lang, date, today));
                }
                answer
            }
            None if days.first().is_some_and(|first| date < first.date) => {
                Answer::written(past(lang))
            }
            None => {
                let last = days.iter().filter(known).map(|day| day.date).next_back();
                Answer::written(match last {
                    Some(last) => too_far(lang, last),
                    None => unavailable(lang, meteofrance::Error::Invalid),
                })
            }
        }
    }

    /// The turn of this question, unless `taken` already.
    fn turn(&self, taken: &mut bool) -> Result<(), Trouble> {
        if !*taken {
            self.take_turn().map_err(Trouble::Busy)?;
            *taken = true;
        }
        Ok(())
    }

    /// One more question to Météo-France, if fewer than MAX_PER_HOUR were
    /// asked in the last hour; else how long until the next one may be.
    fn take_turn(&self) -> Result<(), Duration> {
        let now = Instant::now();
        let mut state = self.state();
        while state
            .asked
            .front()
            .is_some_and(|asked| now.duration_since(*asked) >= HOUR)
        {
            state.asked.pop_front();
        }
        if state.asked.len() >= MAX_PER_HOUR {
            let oldest = state.asked.front().copied().unwrap_or(now);
            return Err(HOUR.saturating_sub(now.duration_since(oldest)));
        }
        state.asked.push_back(now);
        Ok(())
    }

    /// The place written, from those kept, else from Météo-France
    /// ([`find`](Self::find), the turn of the question taken first): with
    /// the name looked for (the place written without its country,
    /// « Londres » for « Londres Royaume-Uni »). `home` is the code of the
    /// rabbit's country.
    async fn lookup(
        &self,
        written: &str,
        home: &str,
        turn_taken: &mut bool,
    ) -> Result<(String, Lookup), Trouble> {
        let (name, countries) = split_country(written);
        let key = format!("{}|{}|{home}", normalized(&name), countries.join(","));
        if let Some((_, lookup)) = self
            .state()
            .places
            .get(&key)
            .filter(|(when, _)| when.elapsed() < PLACE_KEPT)
        {
            return Ok((name, lookup.clone()));
        }
        self.turn(turn_taken)?;
        let lookup = self.find(&name, countries, home).await?;
        let mut state = self.state();
        state
            .places
            .retain(|_, (when, _)| when.elapsed() < PLACE_KEPT);
        if state.places.len() >= MAX_PLACES_KEPT
            && let Some(oldest) = state
                .places
                .iter()
                .min_by_key(|(_, (when, _))| *when)
                .map(|(key, _)| key.clone())
        {
            state.places.remove(&oldest);
        }
        state.places.insert(key, (Instant::now(), lookup.clone()));
        Ok((name, lookup))
    }

    /// The place of `name` on Météo-France, in one of `countries` if any
    /// is written. A large city abroad written in French (« Londres »,
    /// [`exonyms`]) is searched by Météo-France's name ("London"), in its
    /// country or the one written; else, or not found so, the name as
    /// written ([`choose`]). Not found: the first
    /// names Météo-France gives, or those of a shorter search (« Pariss »:
    /// « Pari »).
    async fn find(
        &self,
        name: &str,
        countries: &[&str],
        home: &str,
    ) -> Result<Lookup, meteofrance::Error> {
        let city = exonym(&normalized(name));
        // Searched by Météo-France's name, in its country or the one
        // written (« Londres Canada »: "London" of Ontario); a name that is
        // also a place of France, only with a country.
        let wanted: &[&str] = match city {
            Some(city) if countries.is_empty() && !city.also_in_france => {
                std::slice::from_ref(&city.country)
            }
            _ => countries,
        };
        if let Some(city) = city
            && !wanted.is_empty()
        {
            let places = self.search(city.name).await?;
            if let Some(place) = named_in(&places, city.name, wanted) {
                return Ok(Lookup::Found(Found {
                    place: place.clone(),
                    exonym: Some(city),
                    elsewhere: None,
                }));
            }
        }
        let places = self.search(name).await?;
        if !places.is_empty() {
            return Ok(choose(&places, name, countries, home, city));
        }
        let length = name.chars().count();
        let prefix: String = name.chars().take(length.saturating_sub(2).max(3)).collect();
        if prefix.chars().count() < length {
            let close = self.search(&prefix).await?;
            Ok(Lookup::Close(close.into_iter().take(SUGGESTIONS).collect()))
        } else {
            Ok(Lookup::Close(Vec::new()))
        }
    }

    async fn search(&self, written: &str) -> Result<Vec<Place>, meteofrance::Error> {
        let places = meteofrance::search_places(&self.http, &self.api, written).await?;
        Ok(places.iter().filter_map(Place::of_meteofrance).collect())
    }
}

/// Whether Météo-France's name of `place` is `key` (normalized), or starts
/// with it (« New York » is "New York City").
fn same_name(place: &Place, key: &str) -> bool {
    let found = normalized(&place.name);
    found == key
        || found
            .strip_prefix(key)
            .is_some_and(|rest| rest.starts_with(' '))
}

/// The first place of one of `countries` named `name`.
fn named_in<'a>(places: &'a [Place], name: &str, countries: &[&str]) -> Option<&'a Place> {
    let key = normalized(name);
    places
        .iter()
        .find(|place| countries.contains(&place.country.as_str()) && same_name(place, &key))
}

/// The first place of one of `countries` named `name`, else the first of
/// these countries (« Aix-la-Chapelle Allemagne »: "Aachen").
fn in_countries<'a>(places: &'a [Place], name: &str, countries: &[&str]) -> Option<&'a Place> {
    named_in(places, name, countries).or_else(|| {
        places
            .iter()
            .find(|place| countries.contains(&place.country.as_str()))
    })
}

/// The place of the places Météo-France found for `name` (in its order:
/// the closest match first, then the larger places), `countries` being the
/// codes of the country written after the name (none, one, two for
/// « Congo »), `home` the code of the rabbit's country, `city` the large
/// city abroad of that French name, if any.
///
/// - With a country: its place of that name, else its first place
///   ([`in_countries`]); none in that country, as if it were not written
///   (« Atlanta Georgia » is in the United States, not in Georgia).
/// - Else, among the places of that name (accents and case left aside, or
///   starting with it: « New York » is "New York City"), the first of the
///   rabbit's country (« Paris » is not the one of Texas), else the first;
///   or the only place found.
/// - Else not found: the first names found.
///
/// The answer offers another country when the place is not of the rabbit's
/// country and a place of the same name is in another one (« Rome »: the
/// United States); or, for a large city abroad of a name also of France,
/// when the place is not that city (« Vienne »: Austria).
fn choose(
    places: &[Place],
    name: &str,
    countries: &[&str],
    home: &str,
    city: Option<&Exonym>,
) -> Lookup {
    if !countries.is_empty()
        && let Some(place) = in_countries(places, name, countries)
    {
        return Lookup::Found(Found {
            place: place.clone(),
            exonym: None,
            elsewhere: None,
        });
    }
    let key = normalized(name);
    let named: Vec<&Place> = places
        .iter()
        .filter(|place| same_name(place, &key))
        .collect();
    let Some(&first) = named.first() else {
        return match places {
            [only] => Lookup::Found(Found {
                place: only.clone(),
                exonym: None,
                elsewhere: None,
            }),
            _ => Lookup::Close(places.iter().take(SUGGESTIONS).cloned().collect()),
        };
    };
    let at_home = named.iter().copied().find(|place| place.country == home);
    let chosen = at_home.unwrap_or(first);
    let elsewhere = match city {
        Some(city) if city.country != chosen.country => Some(city.country.to_owned()),
        _ if at_home.is_some() => None,
        _ => named
            .iter()
            .find(|place| place.country != chosen.country)
            .map(|place| place.country.clone()),
    };
    Lookup::Found(Found {
        place: chosen.clone(),
        exonym: None,
        elsewhere,
    })
}

/// The words that may join a place and its country (« Londres au Canada »).
const BEFORE_COUNTRY: [&str; 4] = ["au", "aux", "en", "in"];

/// A place written with its country (« Londres, Royaume-Uni », « Londres
/// Canada », « Londres au Royaume-Uni »): the place, and the codes of the
/// country (none if no country is written). The country is the longest end
/// of the words that names one, a word at least being left before it
/// (« Canada » alone is a place).
fn split_country(written: &str) -> (String, &'static [&'static str]) {
    let words: Vec<&str> = written.split_whitespace().collect();
    for start in 1..words.len() {
        let codes = country_codes(&normalized(&words[start..].join(" ")));
        if !codes.is_empty() {
            let mut place = &words[..start];
            while let [rest @ .., last] = place
                && !rest.is_empty()
                && BEFORE_COUNTRY.contains(&fold(last).as_str())
            {
                place = rest;
            }
            return (place.join(" ").trim_end_matches(',').to_owned(), codes);
        }
    }
    (written.to_owned(), &[])
}

/// « Ce n'est pas le bon ? /meteo Londres, Royaume-Uni », the day to come
/// after it.
fn other_country(lang: Lang, name: &str, country: &str) -> String {
    let country = country_name(country, lang);
    match lang {
        Lang::French => format!("Ce n'est pas le bon ? /meteo {name}, {country}"),
        Lang::English => format!("Not the right one? /meteo {name}, {country}"),
    }
}

/// Folded, hyphens and apostrophes as spaces: « Saint-Malo » and « saint
/// malo » are the same name.
fn normalized(text: &str) -> String {
    fold(text)
        .replace(['-', '\''], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// The name shown for a place found for the name `written`: the French
/// name of a large city abroad (« Pékin »); Météo-France's when it is the
/// one written (« la rochelle »: « La Rochelle »); else the one written,
/// with capitals if it had none, and Météo-France's besides (« Aix-la-
/// Chapelle »: "Aachen").
fn shown(written: &str, found: &Found) -> Shown {
    if let Some(city) = found.exonym {
        return Shown {
            name: city.french.to_owned(),
            meteofrance: None,
        };
    }
    if same_name(&found.place, &normalized(written)) {
        return Shown {
            name: found.place.name.clone(),
            meteofrance: None,
        };
    }
    Shown {
        name: capitals(written),
        meteofrance: Some(found.place.name.clone()),
    }
}

/// A name with capitals at the start of its words, if it had none.
fn capitals(written: &str) -> String {
    if written.chars().any(char::is_uppercase) {
        return written.to_owned();
    }
    let mut shown = String::with_capacity(written.len());
    let mut start = true;
    for c in written.chars() {
        if start {
            shown.extend(c.to_uppercase());
        } else {
            shown.push(c);
        }
        start = matches!(c, ' ' | '-');
    }
    shown
}

fn text(lang: Lang, french: &str, english: &str) -> String {
    match lang {
        Lang::French => french,
        Lang::English => english,
    }
    .to_owned()
}

fn past(lang: Lang) -> String {
    text(
        lang,
        "C'est passé : je ne connais que les prévisions.",
        "That day is past: I only know forecasts.",
    )
}

fn too_far(lang: Lang, last: Date) -> String {
    match lang {
        Lang::French => format!(
            "Trop loin : la météo n'est prévue que jusqu'au {}.",
            day_written(lang, last)
        ),
        Lang::English => format!(
            "Too far: the weather is only forecast until {}.",
            day_written(lang, last)
        ),
    }
}

fn no_place(lang: Lang) -> String {
    text(
        lang,
        "La météo n'est pas réglée : choisis une ville dans la ligne Météo de la page Services \
         du lapin, ou écris la ville après /meteo.",
        "The weather is not set: choose a city in the Weather row of the rabbit's Services \
         page, or write the city after /meteo.",
    )
}

/// What is answered when Météo-France fails (`error`): down for a while, or
/// an answer not understood (also `/pluie`).
pub fn unavailable(lang: Lang, error: meteofrance::Error) -> String {
    tracing::warn!(%error, "weather of elsewhere");
    if error.is_unavailable() {
        text(
            lang,
            "Météo-France ne répond pas : réessaie dans un moment.",
            "Météo-France does not answer: try again in a moment.",
        )
    } else {
        text(
            lang,
            "Météo-France a donné une réponse que je ne comprends pas : réessaie plus tard.",
            "Météo-France gave an answer I do not understand: try again later.",
        )
    }
}

fn trouble_text(lang: Lang, trouble: Trouble) -> String {
    match trouble {
        Trouble::MeteoFrance(error) => unavailable(lang, error),
        Trouble::Busy(wait) => {
            let minutes = wait.as_secs().div_ceil(60).max(1);
            let plural = if minutes > 1 { "s" } else { "" };
            match lang {
                Lang::French => {
                    format!("Trop de demandes de météo : réessaie dans {minutes} minute{plural}.")
                }
                Lang::English => {
                    format!("Too many weather questions: try again in {minutes} minute{plural}.")
                }
            }
        }
    }
}

/// « Je ne trouve pas « Mosco ». Peut-être : Moscow (Russie), … Écris par
/// exemple /meteo Moscow dimanche. »
fn not_found(lang: Lang, written: &str, close: &[Place], date: Date, today: Date) -> String {
    let mut names: Vec<String> = Vec::new();
    for place in close {
        let name = format!("{} ({})", place.name, place.country_shown(lang));
        if !names.contains(&name) {
            names.push(name);
        }
    }
    let day = day_hint(lang, date, today);
    let Some(first) = close.first() else {
        return match lang {
            Lang::French => format!("Je ne trouve pas « {written} » chez Météo-France."),
            Lang::English => format!("I cannot find \"{written}\" at Météo-France."),
        };
    };
    match lang {
        Lang::French => format!(
            "Je ne trouve pas « {written} ». Peut-être : {}. Écris par exemple /meteo {}{day}.",
            names.join(", "),
            first.name
        ),
        Lang::English => format!(
            "I cannot find \"{written}\". Perhaps: {}. Write for instance /meteo {}{day}.",
            names.join(", "),
            first.name
        ),
    }
}

/// The day to write again after a name (« demain », « dimanche », « le
/// 21 »), with its space; nothing for today.
fn day_hint(lang: Lang, date: Date, today: Date) -> String {
    let ahead = (date - today).get_days();
    match (lang, ahead) {
        (_, 0) => String::new(),
        (Lang::French, 1) => " demain".to_owned(),
        (Lang::English, 1) => " tomorrow".to_owned(),
        (_, 2..=6) => format!(" {}", weekday_name(lang, date)),
        (Lang::French, _) => format!(" le {}", date.day()),
        (Lang::English, _) => format!(" on {} {}", month_name(lang, date), date.day()),
    }
}

/// The forecast of the day, written and to say.
fn forecast(
    lang: Lang,
    fahrenheit: bool,
    shown: &Shown,
    place: &Place,
    day: &DayForecast,
) -> Answer {
    let country = match &shown.meteofrance {
        Some(name) => format!("{name}, {}", place.country_shown(lang)),
        None => place.country_shown(lang),
    };
    let shown = &shown.name;
    let spoken_country = country_name(&place.country, lang);
    let sky = sky_words(lang, day);
    let (min, max) = (
        degrees(day.min.unwrap_or_default(), fahrenheit),
        degrees(day.max.unwrap_or_default(), fahrenheit),
    );
    let unit = if fahrenheit { "°F" } else { "°C" };
    let sky_written = sky
        .as_ref()
        .map(|sky| format!("{sky}, "))
        .unwrap_or_default();
    let date = day_written(lang, day.date);
    let date_spoken = day_spoken(lang, day.date);
    let (minus, unit_spoken) = match (lang, fahrenheit) {
        (Lang::French, false) => ("moins", "degrés"),
        (Lang::French, true) => ("moins", "degrés Fahrenheit"),
        (Lang::English, false) => ("minus", "degrees"),
        (Lang::English, true) => ("minus", "degrees Fahrenheit"),
    };
    let written = |value: i64| {
        if value < 0 {
            format!("\u{2212}{}", value.unsigned_abs())
        } else {
            value.to_string()
        }
    };
    let said = |value: i64| {
        if value < 0 {
            format!("{minus} {}", value.unsigned_abs())
        } else {
            value.to_string()
        }
    };
    let (line, spoken) = match lang {
        Lang::French => (
            format!(
                "{shown} ({country}), {date} : {sky_written}de {} à {} {unit}.",
                written(min),
                written(max)
            ),
            format!(
                "{shown}, {spoken_country}. {} : {sky_written}de {} à {} {unit_spoken}.",
                capitalized(&date_spoken),
                said(min),
                said(max)
            ),
        ),
        Lang::English => (
            format!(
                "{shown} ({country}), {date}: {sky_written}from {} to {} {unit}.",
                written(min),
                written(max)
            ),
            format!(
                "{shown}, {spoken_country}. {date_spoken}: {sky_written}from {} to {} {unit_spoken}.",
                said(min),
                said(max)
            ),
        ),
    };
    Answer {
        text: line,
        spoken: Some(spoken),
    }
}

/// The sky of the day in words: in French, Météo-France's when it is in
/// French (« neige faible »), else its kind (« pluie »: Météo-France also
/// answers "Slight rain" for Paris, asked in French); in English, its kind
/// ("snow"), Météo-France answering in French as often as not.
fn sky_words(lang: Lang, day: &DayForecast) -> Option<String> {
    let kind = day.sky().map(|(kind, _)| kind);
    let words = match lang {
        Lang::French if french_sky(&day.description).is_some() => {
            let mut chars = day.description.trim().chars();
            let first = chars.next()?;
            return Some(first.to_lowercase().chain(chars).collect());
        }
        Lang::French => match kind? {
            "sunny" => "ensoleillé",
            "cloudy" => "nuageux",
            "rainy" => "pluie",
            "snowy" => "neige",
            "foggy" => "brouillard",
            "stormy" => "orages",
            _ => return None,
        },
        Lang::English => match kind {
            Some("sunny") => "sunny",
            Some("cloudy") => "cloudy",
            Some("rainy") => "rain",
            Some("snowy") => "snow",
            Some("foggy") => "fog",
            Some("stormy") => "storms",
            _ if !day.description.is_empty() => return Some(day.description.trim().to_owned()),
            _ => return None,
        },
    };
    Some(words.to_owned())
}

/// Degrees rounded, in °C or °F.
fn degrees(celsius: f64, fahrenheit: bool) -> i64 {
    let value = if fahrenheit {
        celsius * 1.8 + 32.0
    } else {
        celsius
    };
    // Rounded: well within i64 (a temperature).
    #[allow(clippy::cast_possible_truncation)]
    let rounded = value.round() as i64;
    rounded
}

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// « dimanche 13 décembre », « mardi 1er décembre », "Sunday 13 December".
fn day_written(lang: Lang, date: Date) -> String {
    format!(
        "{} {}",
        weekday_name(lang, date),
        date_written(lang, date, false)
    )
}

/// « 13 décembre », « 1er mai 2027 », "13 December" (`year`: with the
/// year).
pub fn date_written(lang: Lang, date: Date, year: bool) -> String {
    let day = match (lang, date.day()) {
        (Lang::French, 1) => "1er".to_owned(),
        (_, day) => day.to_string(),
    };
    let month = month_name(lang, date);
    if year {
        format!("{day} {month} {}", date.year())
    } else {
        format!("{day} {month}")
    }
}

/// As written, but « premier » for « 1er ».
fn day_spoken(lang: Lang, date: Date) -> String {
    match (lang, date.day()) {
        (Lang::French, 1) => format!(
            "{} premier {}",
            weekday_name(lang, date),
            month_name(lang, date)
        ),
        _ => day_written(lang, date),
    }
}

pub(crate) fn weekday_name(lang: Lang, date: Date) -> &'static str {
    let index = usize::try_from(date.weekday().to_monday_zero_offset()).unwrap_or_default();
    let names = match lang {
        Lang::French => [
            "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche",
        ],
        Lang::English => [
            "Monday",
            "Tuesday",
            "Wednesday",
            "Thursday",
            "Friday",
            "Saturday",
            "Sunday",
        ],
    };
    names.get(index).copied().unwrap_or_default()
}

pub(crate) fn month_name(lang: Lang, date: Date) -> &'static str {
    let index = usize::try_from(date.month() - 1).unwrap_or_default();
    let names = match lang {
        Lang::French => [
            "janvier",
            "février",
            "mars",
            "avril",
            "mai",
            "juin",
            "juillet",
            "août",
            "septembre",
            "octobre",
            "novembre",
            "décembre",
        ],
        Lang::English => [
            "January",
            "February",
            "March",
            "April",
            "May",
            "June",
            "July",
            "August",
            "September",
            "October",
            "November",
            "December",
        ],
    };
    names.get(index).copied().unwrap_or_default()
}

#[cfg(test)]
mod tests;
