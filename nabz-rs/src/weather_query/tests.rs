use jiff::civil::date;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::*;

/// Saturday 12 December 2026.
const TODAY: Date = date(2026, 12, 12);

/// What a fake Météo-France answers a request (its path and query): a
/// status and a body.
type Answers = fn(&str) -> (u16, Vec<u8>);

/// A fake Météo-France: `answer` gives the status and body of each request
/// (by its path and query); the requests are kept, in order.
struct Fake {
    api: String,
    requests: Arc<Mutex<Vec<String>>>,
}

impl Fake {
    async fn start(answer: Answers) -> anyhow::Result<Self> {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let api = format!("http://{}", listener.local_addr()?);
        let requests = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&requests);
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let kept = Arc::clone(&kept);
                tokio::spawn(async move {
                    let mut request = Vec::new();
                    let mut byte = [0; 1];
                    while !request.ends_with(b"\r\n\r\n") {
                        match socket.read(&mut byte).await {
                            Ok(1) => request.push(byte[0]),
                            _ => return,
                        }
                    }
                    let request = String::from_utf8_lossy(&request);
                    let path = request.split(' ').nth(1).unwrap_or_default().to_owned();
                    let (status, body) = answer(&path);
                    kept.lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .push(path);
                    let mut written = format!(
                        "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    )
                    .into_bytes();
                    written.extend_from_slice(&body);
                    let _ = socket.write_all(&written).await;
                    let _ = socket.shutdown().await;
                });
            }
        });
        Ok(Fake { api, requests })
    }

    fn requests(&self) -> Vec<String> {
        self.requests
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn queries(&self) -> anyhow::Result<WeatherQueries> {
        Ok(WeatherQueries::with_api(&self.api)?)
    }
}

fn place(name: &str, country: &str, admin2: Option<&str>) -> Value {
    json!({"insee": null, "name": name, "lat": 55.75, "lon": 37.62, "country": country,
           "admin": "", "admin2": admin2, "postCode": null})
}

/// 15 days from today, as Météo-France gives them: dated at midnight UTC,
/// the last one without sky nor temperatures. Sunday: −8 to −3.4 °C.
fn forecast() -> Vec<u8> {
    let days: Vec<Value> = (0..15)
        .map(|ahead| {
            let day = TODAY.checked_add(Span::new().days(ahead)).unwrap_or(TODAY);
            let dt = day
                .to_zoned(jiff::tz::TimeZone::UTC)
                .map(|midnight| midnight.timestamp().as_second())
                .unwrap_or_default();
            if ahead == 14 {
                json!({"dt": dt, "T": {"min": null, "max": null}})
            } else {
                json!({"dt": dt, "T": {"min": -8, "max": -3.4},
                       "weather12H": {"icon": "p18j", "desc": "Neige faible"}})
            }
        })
        .collect();
    json!({"position": {"name": "Moscow"}, "daily_forecast": days})
        .to_string()
        .into_bytes()
}

fn ok(body: Value) -> (u16, Vec<u8>) {
    (200, body.to_string().into_bytes())
}

/// Météo-France as seen from this PC (formats and answers of December
/// 2026, cut to their first places).
fn meteofrance(path: &str) -> (u16, Vec<u8>) {
    let search = path
        .split("&q=")
        .nth(1)
        .unwrap_or_default()
        .replace('+', " ")
        .replace("%20", " ");
    if path.starts_with("/forecast") {
        return (200, forecast());
    }
    match search.as_str() {
        "Moscow" => ok(json!([
            place("Moscow", "RU", None),
            place("Moscow", "US", Some("057")),
        ])),
        "Mosco" => ok(json!([
            place("Moscow", "RU", None),
            place("Moscow", "US", Some("057")),
            place("Moscow Mills", "US", None),
            place("Voskopojë", "AL", None),
        ])),
        "la rochelle" => ok(json!([
            place("La Rochelle", "FR", Some("17")),
            place("La Rochelle", "FR", Some("70")),
        ])),
        "New York" => ok(json!([
            place("New York City", "US", None),
            place("New York Mills", "US", Some("065")),
        ])),
        "Pari" => ok(json!([place("Paris", "FR", Some("75"))])),
        "Londres" => ok(json!([
            place("Londres", "AR", None),
            place("Saint-Martin-de-Londres", "FR", Some("34")),
            place("Notre-Dame-de-Londres", "FR", Some("34")),
            place("Mas-de-Londres", "FR", Some("34")),
            place("London", "GB", Some("GLA")),
            place("London", "US", Some("107")),
        ])),
        "London" => ok(json!([
            place("London", "GB", Some("GLA")),
            place("London", "CA", None),
            place("London", "US", Some("097")),
        ])),
        "Pekin" => ok(json!([
            place("Pekin", "US", Some("179")),
            place("Beijing", "CN", None),
        ])),
        "Beijing" => ok(json!([
            place("Beijing", "CN", None),
            place("Beijinglu", "CN", None),
        ])),
        "Atlanta" => ok(json!([
            place("Atlanta", "US", Some("121")),
            place("Atlanta", "US", Some("067")),
        ])),
        "Kinshasa" => ok(json!([place("Kinshasa", "CD", None)])),
        "Brazzaville" => ok(json!([place("Brazzaville", "CG", None)])),
        "Toulouse" => ok(json!([
            place("Toulouse", "FR", Some("31")),
            place("Toulouse-le-Château", "FR", Some("39")),
            place("Vieille-Toulouse", "FR", Some("31")),
        ])),
        "Le Caire" => ok(json!([
            place("Le Caire", "FR", Some("04")),
            place("Cairo", "EG", None),
        ])),
        "Cairo" => ok(json!([
            place("Cairo", "EG", None),
            place("Cairo", "US", Some("131")),
        ])),
        "Vienne" => ok(json!([
            place("Vienne", "FR", Some("38")),
            place("Vienne-en-Val", "FR", Some("45")),
        ])),
        "Vienna" => ok(json!([
            place("Vienna", "AT", Some("900")),
            place("Vienna", "US", Some("059")),
        ])),
        // Not Météo-France's answer: a place of the country written under
        // another name.
        "Aix-la-Chapelle" => ok(json!([
            place("Aix-les-Bains", "FR", Some("73")),
            place("Aachen", "DE", Some("05334")),
        ])),
        "Paris" => ok(json!([
            place("Paris", "FR", Some("75")),
            place("Paris", "US", Some("277")),
            place("Paris", "CA", None),
        ])),
        "Rome" => ok(json!([
            place("Rome", "IT", Some("RM")),
            place("Rome", "US", Some("115")),
            place("Romenay", "FR", Some("71")),
        ])),
        _ => ok(json!([])),
    }
}

/// The searches asked, in order.
fn searches(fake: &Fake) -> Vec<String> {
    fake.requests()
        .iter()
        .filter_map(|request| {
            request
                .strip_prefix("/places?")
                .and_then(|query| query.split("&q=").nth(1))
                .map(|search| search.replace('+', " "))
        })
        .collect()
}

fn answers(lang: Lang) -> Rabbit {
    Rabbit {
        lang,
        ..Rabbit::default()
    }
}

async fn ask(queries: &WeatherQueries, text: &str, rabbit: &Rabbit) -> Answer {
    queries.answer(&parse(text, TODAY), rabbit, TODAY).await
}

#[tokio::test]
async fn forecasts_of_elsewhere() -> anyhow::Result<()> {
    let fake = Fake::start(meteofrance).await?;
    let queries = fake.queries()?;
    let french = answers(Lang::French);
    let moscow = ask(&queries, "météo à Moscou dimanche", &french).await;
    assert_eq!(
        moscow.text,
        "Moscou (Russie), dimanche 13 décembre : neige faible, de \u{2212}8 à \u{2212}3 °C."
    );
    assert_eq!(
        moscow.spoken.as_deref(),
        Some("Moscou, Russie. Dimanche 13 décembre : neige faible, de moins 8 à moins 3 degrés.")
    );
    let requests = fake.requests();
    assert!(
        requests[0].starts_with("/places?token=") && requests[0].ends_with("&q=Moscow"),
        "{requests:?}"
    );
    assert!(
        requests[1].starts_with("/forecast?token=") && requests[1].contains("&lang=fr"),
        "{requests:?}"
    );

    let rochelle = ask(&queries, "la rochelle samedi", &french).await;
    assert_eq!(
        rochelle.text,
        "La Rochelle (France, 17), samedi 12 décembre : neige faible, de \u{2212}8 à \u{2212}3 °C."
    );
    let new_york = ask(&queries, "New York le 14", &french).await;
    assert!(
        new_york
            .text
            .starts_with("New York City (États-Unis), lundi 14 décembre : "),
        "{new_york:?}"
    );
    let english = Rabbit {
        lang: Lang::English,
        fahrenheit: true,
        ..Rabbit::default()
    };
    let in_english = ask(&queries, "weather in Moscou tomorrow", &english).await;
    assert_eq!(
        in_english.text,
        "Moscou (Russia), Sunday 13 December: snow, from 18 to 26 °F."
    );
    assert_eq!(
        in_english.spoken.as_deref(),
        Some("Moscou, Russia. Sunday 13 December: snow, from 18 to 26 degrees Fahrenheit.")
    );
    Ok(())
}

/// No place said: the rabbit's, without searching it; none chosen: said.
#[tokio::test]
async fn the_rabbits_place() -> anyhow::Result<()> {
    let fake = Fake::start(meteofrance).await?;
    let queries = fake.queries()?;
    let rabbit = Rabbit {
        place: Place::of_meteofrance(
            json!({"name": "Brest", "country": "FR", "admin2": "29", "lat": 48.39, "lon": -4.49})
                .as_object()
                .unwrap_or(&Map::new()),
        ),
        ..Rabbit::default()
    };
    let tomorrow = ask(&queries, "/meteo demain", &rabbit).await;
    assert_eq!(
        tomorrow.text,
        "Brest (France, 29), dimanche 13 décembre : neige faible, de \u{2212}8 à \u{2212}3 °C."
    );
    let requests = fake.requests();
    assert_eq!(requests.len(), 1, "{requests:?}");
    assert!(requests[0].contains("lat=48.39&lon=-4.49"), "{requests:?}");
    let nowhere = ask(&queries, "/meteo demain", &Rabbit::default()).await;
    assert!(
        nowhere.text.starts_with("La météo n'est pas réglée"),
        "{nowhere:?}"
    );
    assert_eq!(nowhere.spoken, None);
    Ok(())
}

#[tokio::test]
async fn places_not_found() -> anyhow::Result<()> {
    let fake = Fake::start(meteofrance).await?;
    let queries = fake.queries()?;
    let french = answers(Lang::French);
    // Several names, none the one written: the first three, once each.
    let mosco = ask(&queries, "Mosco lundi", &french).await;
    assert_eq!(
        mosco.text,
        "Je ne trouve pas « Mosco ». Peut-être : Moscow (Russie), Moscow (États-Unis), \
         Moscow Mills (États-Unis). Écris par exemple /meteo Moscow lundi."
    );
    assert_eq!(mosco.spoken, None);
    // Nothing: the names of a shorter search.
    let pariss = ask(&queries, "Pariss le 21", &french).await;
    assert_eq!(
        pariss.text,
        "Je ne trouve pas « Pariss ». Peut-être : Paris (France, 75). Écris par exemple /meteo \
         Paris le 21."
    );
    let nothing = ask(&queries, "Xyzzyq", &french).await;
    assert_eq!(
        nothing.text,
        "Je ne trouve pas « Xyzzyq » chez Météo-France."
    );
    let english = ask(&queries, "Mosco tomorrow", &answers(Lang::English)).await;
    assert!(
        english
            .text
            .ends_with("Write for instance /meteo Moscow tomorrow."),
        "{english:?}"
    );
    // No forecast asked for a place not found.
    let requests = fake.requests();
    assert!(
        requests
            .iter()
            .all(|request| request.starts_with("/places")),
        "{requests:?}"
    );
    Ok(())
}

/// Several places of the name written: the one of the country written,
/// else of the rabbit's country, else the first, with a line to ask for
/// another country.
#[tokio::test]
async fn places_of_the_same_name() -> anyhow::Result<()> {
    let fake = Fake::start(meteofrance).await?;
    let queries = fake.queries()?;
    let french = answers(Lang::French);
    let sunday = "dimanche 13 décembre : neige faible, de \u{2212}8 à \u{2212}3 °C.";
    // The country written, in French or in English, with or without comma.
    for asked in [
        "/meteo Londres, Royaume-Uni demain",
        "/meteo londres royaume uni dimanche",
        "météo à Londres au Royaume-Uni dimanche",
        "/meteo Londres Angleterre dimanche",
    ] {
        let london = ask(&queries, asked, &french).await;
        assert_eq!(
            london.text,
            format!("Londres (Royaume-Uni), {sunday}"),
            "{asked}"
        );
    }
    // Another country: the London of that country, the one of Argentina.
    let canada = ask(&queries, "/meteo Londres Canada dimanche", &french).await;
    assert_eq!(canada.text, format!("Londres (Canada), {sunday}"));
    let argentina = ask(&queries, "/meteo Londres Argentine dimanche", &french).await;
    assert_eq!(argentina.text, format!("Londres (Argentine), {sunday}"));
    // In France: Paris is Paris, without a line.
    let paris = ask(&queries, "/meteo Paris dimanche", &french).await;
    assert_eq!(paris.text, format!("Paris (France, 75), {sunday}"));
    // None in France: the first, the line for another of the name, not
    // for Romenay.
    let rome = ask(&queries, "/meteo Rome le 21", &french).await;
    assert!(
        rome.text.starts_with("Rome (Italie), lundi 21 décembre : ")
            && rome
                .text
                .ends_with("\nCe n'est pas le bon ? /meteo Rome, États-Unis le 21"),
        "{rome:?}"
    );
    Ok(())
}

/// The rabbit's country, not its language: Paris for a rabbit set to
/// English is in France; for a rabbit of the United States, in Texas.
#[tokio::test]
async fn paris_for_a_rabbit_in_english() -> anyhow::Result<()> {
    let fake = Fake::start(meteofrance).await?;
    let queries = fake.queries()?;
    let english = ask(&queries, "/meteo Paris tomorrow", &answers(Lang::English)).await;
    assert_eq!(
        english.text,
        "Paris (France, 75), Sunday 13 December: snow, from \u{2212}8 to \u{2212}3 °C."
    );
    let texan = Rabbit {
        lang: Lang::English,
        place: Some(Place {
            name: "Dallas".to_owned(),
            country: "US".to_owned(),
            admin2: String::new(),
            lat: 32.78,
            lon: -96.8,
        }),
        fahrenheit: false,
    };
    let texas = ask(&queries, "/meteo Paris tomorrow", &texan).await;
    assert!(
        texas
            .text
            .starts_with("Paris (United States), Sunday 13 December: "),
        "{texas:?}"
    );
    assert!(!texas.text.contains("Not the right one"), "{texas:?}");
    Ok(())
}

/// « Londres » is London first (Météo-France finds one in Argentina first),
/// searched by its English name, without a line.
#[tokio::test]
async fn londres_is_london_first() -> anyhow::Result<()> {
    let fake = Fake::start(meteofrance).await?;
    let queries = fake.queries()?;
    let londres = ask(&queries, "/meteo Londres dimanche", &answers(Lang::French)).await;
    assert_eq!(
        londres.text,
        "Londres (Royaume-Uni), dimanche 13 décembre : neige faible, de \u{2212}8 à \u{2212}3 °C."
    );
    assert_eq!(
        londres.spoken.as_deref(),
        Some(
            "Londres, Royaume-Uni. Dimanche 13 décembre : neige faible, de moins 8 à moins 3 \
             degrés."
        )
    );
    assert_eq!(searches(&fake), ["London"]);
    Ok(())
}

/// « Pékin » is Beijing, not Pekin of Illinois.
#[tokio::test]
async fn pekin_is_beijing() -> anyhow::Result<()> {
    let fake = Fake::start(meteofrance).await?;
    let queries = fake.queries()?;
    for asked in ["Pékin demain", "pekin demain", "Pékin, Chine demain"] {
        let beijing = ask(&queries, asked, &answers(Lang::French)).await;
        assert!(
            beijing
                .text
                .starts_with("Pékin (Chine), dimanche 13 décembre : "),
            "{asked}: {beijing:?}"
        );
    }
    let english = ask(&queries, "Pékin tomorrow", &answers(Lang::English)).await;
    assert!(
        english
            .text
            .starts_with("Pékin (China), Sunday 13 December: "),
        "{english:?}"
    );
    assert!(searches(&fake).iter().all(|search| search == "Beijing"));
    Ok(())
}

/// A country written where no place has that name is left aside: the
/// state of Georgia is in the United States.
#[tokio::test]
async fn atlanta_georgia_is_the_us() -> anyhow::Result<()> {
    let fake = Fake::start(meteofrance).await?;
    let queries = fake.queries()?;
    let atlanta = ask(&queries, "Atlanta Georgia demain", &answers(Lang::French)).await;
    assert!(
        atlanta
            .text
            .starts_with("Atlanta (États-Unis), dimanche 13 décembre : ")
            && !atlanta.text.contains("Ce n'est pas le bon"),
        "{atlanta:?}"
    );
    assert_eq!(searches(&fake), ["Atlanta"]);
    Ok(())
}

/// « Congo » is either Congo; « RDC » the one of Kinshasa.
#[tokio::test]
async fn kinshasa_congo() -> anyhow::Result<()> {
    let fake = Fake::start(meteofrance).await?;
    let queries = fake.queries()?;
    let french = answers(Lang::French);
    for asked in ["Kinshasa Congo demain", "Kinshasa RDC demain"] {
        let kinshasa = ask(&queries, asked, &french).await;
        assert!(
            kinshasa
                .text
                .starts_with("Kinshasa (République démocratique du Congo), dimanche"),
            "{asked}: {kinshasa:?}"
        );
    }
    let brazzaville = ask(&queries, "Brazzaville, Congo demain", &french).await;
    assert!(
        brazzaville
            .text
            .starts_with("Brazzaville (Congo), dimanche"),
        "{brazzaville:?}"
    );
    Ok(())
}

/// A place of the country written but of another name shows
/// Météo-France's name; a country without the place is left aside, the
/// country shown says where the place is.
#[tokio::test]
async fn country_written_other_name_is_shown() -> anyhow::Result<()> {
    let fake = Fake::start(meteofrance).await?;
    let queries = fake.queries()?;
    let french = answers(Lang::French);
    let aachen = ask(&queries, "Aix-la-Chapelle Allemagne demain", &french).await;
    assert!(
        aachen
            .text
            .starts_with("Aix-la-Chapelle (Aachen, Allemagne), dimanche 13 décembre : "),
        "{aachen:?}"
    );
    assert_eq!(
        aachen
            .spoken
            .as_deref()
            .map(|spoken| spoken.split('.').next()),
        Some(Some("Aix-la-Chapelle, Allemagne"))
    );
    let toulouse = ask(&queries, "Toulouse Belgique demain", &french).await;
    assert!(
        toulouse
            .text
            .starts_with("Toulouse (France, 31), dimanche 13 décembre : "),
        "{toulouse:?}"
    );
    Ok(())
}

/// A large city abroad whose French name is also a place of France: the one
/// of France, and a line for the other; with its country, the other.
#[tokio::test]
async fn names_also_of_france() -> anyhow::Result<()> {
    let fake = Fake::start(meteofrance).await?;
    let queries = fake.queries()?;
    let french = answers(Lang::French);
    let caire = ask(&queries, "Le Caire demain", &french).await;
    assert!(
        caire.text.starts_with("Le Caire (France, 04), dimanche")
            && caire
                .text
                .ends_with("\nCe n'est pas le bon ? /meteo Le Caire, Égypte demain"),
        "{caire:?}"
    );
    let cairo = ask(&queries, "/meteo Le Caire, Égypte demain", &french).await;
    assert!(
        cairo.text.starts_with("Le Caire (Égypte), dimanche"),
        "{cairo:?}"
    );
    let vienne = ask(&queries, "Vienne demain", &french).await;
    assert!(
        vienne.text.starts_with("Vienne (France, 38), dimanche")
            && vienne
                .text
                .ends_with("\nCe n'est pas le bon ? /meteo Vienne, Autriche demain"),
        "{vienne:?}"
    );
    let vienna = ask(&queries, "Vienne Autriche demain", &french).await;
    assert!(
        vienna.text.starts_with("Vienne (Autriche), dimanche"),
        "{vienna:?}"
    );
    let isere = ask(&queries, "Vienne France demain", &french).await;
    assert!(
        isere.text.starts_with("Vienne (France, 38), dimanche") && !isere.text.contains('\n'),
        "{isere:?}"
    );
    Ok(())
}

#[test]
fn countries_written() {
    let none: &[&str] = &[];
    for (written, place, countries) in [
        ("Londres Royaume-Uni", "Londres", &["GB"][..]),
        ("Londres, Royaume-Uni", "Londres", &["GB"]),
        ("Londres au Canada", "Londres", &["CA"]),
        ("Wellington Nouvelle Zélande", "Wellington", &["NZ"]),
        ("Saint-Denis Réunion", "Saint-Denis", &["RE"]),
        ("New York USA", "New York", &["US"]),
        ("Kinshasa Congo", "Kinshasa", &["CG", "CD"]),
        // A country alone is a place; a place that ends with no country
        // keeps its words.
        ("Canada", "Canada", none),
        ("Aix en Provence", "Aix en Provence", none),
    ] {
        assert_eq!(
            split_country(written),
            (place.to_owned(), countries),
            "{written}"
        );
    }
}

/// Days out of reach are answered without asking Météo-France.
#[tokio::test]
async fn days_out_of_reach() -> anyhow::Result<()> {
    let fake = Fake::start(meteofrance).await?;
    let queries = fake.queries()?;
    let french = answers(Lang::French);
    let far = ask(&queries, "Moscou 22/12", &french).await;
    assert_eq!(
        far.text,
        "Trop loin : la météo n'est prévue que jusqu'au lundi 21 décembre."
    );
    let past = ask(&queries, "Moscou 10/12", &french).await;
    assert_eq!(past.text, "C'est passé : je ne connais que les prévisions.");
    let impossible = ask(&queries, "Moscou 31/04/2027", &french).await;
    assert_eq!(impossible.text, "Cette date n'existe pas.");
    assert!(fake.requests().is_empty());
    let long = ask(&queries, &format!("{} demain", "x".repeat(81)), &french).await;
    assert_eq!(long.text, "Ce nom de ville est trop long.");
    Ok(())
}

/// A forecast shorter than asked: too far, until its last known day.
#[tokio::test]
async fn short_forecasts() -> anyhow::Result<()> {
    let fake = Fake::start(|path| {
        if path.starts_with("/forecast") {
            let day = |date: Date, max: Value| {
                let dt = date
                    .to_zoned(jiff::tz::TimeZone::UTC)
                    .map(|midnight| midnight.timestamp().as_second())
                    .unwrap_or_default();
                json!({"dt": dt, "T": {"min": 1, "max": max}})
            };
            ok(json!({"daily_forecast": [
                day(date(2026, 12, 13), json!(4)),
                day(date(2026, 12, 14), Value::Null),
            ]}))
        } else {
            ok(json!([place("Tokyo", "JP", None)]))
        }
    })
    .await?;
    let queries = fake.queries()?;
    let french = answers(Lang::French);
    let far = ask(&queries, "Tokyo lundi", &french).await;
    assert_eq!(
        far.text,
        "Trop loin : la météo n'est prévue que jusqu'au dimanche 13 décembre."
    );
    // Already tomorrow over there: today is past.
    let today = ask(&queries, "Tokyo", &french).await;
    assert_eq!(
        today.text,
        "C'est passé : je ne connais que les prévisions."
    );
    // No sky: the temperatures alone.
    let sunday = ask(&queries, "Tokyo dimanche", &french).await;
    assert_eq!(
        sunday.text,
        "Tokyo (Japon), dimanche 13 décembre : de 1 à 4 °C."
    );
    Ok(())
}

#[tokio::test]
async fn meteofrance_in_trouble() -> anyhow::Result<()> {
    let french = answers(Lang::French);
    let fake = Fake::start(|path| {
        if path.starts_with("/forecast") {
            (200, vec![b' '; meteofrance::MAX_JSON_BYTES + 1])
        } else {
            ok(json!([place("Moscow", "RU", None)]))
        }
    })
    .await?;
    let too_large = ask(&fake.queries()?, "Moscou", &french).await;
    assert_eq!(
        too_large.text,
        "Météo-France a donné une réponse que je ne comprends pas : réessaie plus tard."
    );
    // Busy or down: try again in a moment; another status: not understood.
    let busy: [Answers; 2] = [|_| (429, Vec::new()), |_| (503, Vec::new())];
    for answer in busy {
        let fake = Fake::start(answer).await?;
        let down = ask(&fake.queries()?, "Moscou", &french).await;
        assert_eq!(
            down.text,
            "Météo-France ne répond pas : réessaie dans un moment."
        );
    }
    let fake = Fake::start(|_| (404, Vec::new())).await?;
    let refused = ask(&fake.queries()?, "Moscou", &french).await;
    assert!(
        refused.text.starts_with("Météo-France a donné"),
        "{refused:?}"
    );
    // A redirection is not followed (the token would go with it).
    let fake = Fake::start(|_| (302, Vec::new())).await?;
    let moved = ask(&fake.queries()?, "Moscou", &french).await;
    assert!(moved.text.starts_with("Météo-France a donné"), "{moved:?}");
    // A port nobody listens on (bound then freed).
    let free = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let api = format!("http://{}", free.local_addr()?);
    drop(free);
    let unreachable = ask(&WeatherQueries::with_api(&api)?, "Moscou", &french).await;
    assert_eq!(
        unreachable.text,
        "Météo-France ne répond pas : réessaie dans un moment."
    );
    Ok(())
}

/// A place found is searched once a day; « Saint-Malo » and « saint
/// malo » are the same.
#[tokio::test]
async fn places_kept() -> anyhow::Result<()> {
    let fake = Fake::start(|path| {
        if path.starts_with("/forecast") {
            (200, forecast())
        } else {
            ok(json!([
                place("Saint-Malo", "FR", Some("35")),
                place("Saint-Malo-de-Phily", "FR", Some("35"))
            ]))
        }
    })
    .await?;
    let queries = fake.queries()?;
    let french = answers(Lang::French);
    let first = ask(&queries, "saint malo demain", &french).await;
    assert!(
        first.text.starts_with("Saint-Malo (France, 35), dimanche"),
        "{first:?}"
    );
    let again = ask(&queries, "Saint-Malo demain", &french).await;
    assert_eq!(again.text, first.text);
    let searches = fake
        .requests()
        .iter()
        .filter(|request| request.starts_with("/places"))
        .count();
    assert_eq!(searches, 1);
    Ok(())
}

/// Ten questions an hour; the eleventh waits for the first to be an hour
/// old.
#[tokio::test(start_paused = true)]
async fn ten_questions_an_hour() -> anyhow::Result<()> {
    let queries = WeatherQueries::with_api("http://127.0.0.1:9")?;
    for _ in 0..MAX_PER_HOUR {
        assert_eq!(queries.take_turn(), Ok(()));
        tokio::time::advance(Duration::from_secs(60)).await;
    }
    assert_eq!(queries.take_turn(), Err(Duration::from_secs(3600 - 600)));
    let refused = ask(&queries, "Moscou", &answers(Lang::French)).await;
    assert_eq!(
        refused.text,
        "Trop de demandes de météo : réessaie dans 50 minutes."
    );
    tokio::time::advance(Duration::from_secs(3000)).await;
    assert_eq!(queries.take_turn(), Ok(()));
    assert!(queries.take_turn().is_err());
    Ok(())
}

/// Days of real forecasts, as Météo-France gave them on Saturday 12
/// December 2026 at 17:22 UTC (already Sunday in Tokyo, still Saturday
/// morning in Los Angeles): each day dated by its midnight UTC, the date of
/// the day over there.
const TOKYO: &str = r#"{"position": {"name": "Kawaguchi", "country": "JP",
    "timezone": "Asia/Tokyo"}, "daily_forecast": [
    {"dt": 1797033600, "T": {"min": 5.4, "max": 14.3}, "weather12H": {"icon": "p3j", "desc": "Très nuageux"}},
    {"dt": 1797120000, "T": {"min": 7, "max": 10.9}, "weather12H": {"icon": "p3bisj", "desc": "Couvert"}},
    {"dt": 1797206400, "T": {"min": 4.9, "max": 8}, "weather12H": {"icon": "p13terj", "desc": "Pluie faible"}}]}"#;
const LOS_ANGELES: &str = r#"{"position": {"name": "Huntington Park", "country": "US",
    "timezone": "America/Los_Angeles"}, "daily_forecast": [
    {"dt": 1797033600, "T": {"min": 8.5, "max": 19.4}, "weather12H": {"icon": "p1j", "desc": "Ensoleillé"}},
    {"dt": 1797120000, "T": {"min": 5, "max": 16.8}, "weather12H": {"icon": "p1j", "desc": "Ensoleillé"}},
    {"dt": 1797206400, "T": {"min": 5.4, "max": 19.7}, "weather12H": {"icon": "p1j", "desc": "Ensoleillé"}}]}"#;
/// Paris the same day, in English although asked in French.
const PARIS: &str = r#"{"position": {"name": "Paris", "country": "FR - France"}, "daily_forecast": [
    {"dt": 1797033600, "T": {"min": 1.1, "max": 11.1, "sea": null}, "weather12H": {"icon": "p12j", "desc": "Slight rain"}},
    {"dt": 1797120000, "T": {"min": 6.5, "max": 12.1, "sea": null}, "weather12H": {"icon": "p13bisj", "desc": "Slight showers"}},
    {"dt": 1797206400, "T": {"min": 8.1, "max": 12.4, "sea": null}, "weather12H": {"icon": "p2j", "desc": "Cloudy"}}]}"#;

/// Real forecasts, by the longitude asked (Tokyo, Los Angeles, Paris).
fn real(path: &str) -> (u16, Vec<u8>) {
    if !path.starts_with("/forecast") {
        let name = path
            .split("&q=")
            .nth(1)
            .unwrap_or_default()
            .replace('+', " ");
        let (lat, lon, country) = match name.as_str() {
            "Tokyo" => (35.69, 139.69, "JP"),
            "Los Angeles" => (34.05, -118.24, "US"),
            _ => (48.85, 2.35, "FR"),
        };
        return ok(json!([{"name": name, "country": country, "admin2": null,
                          "lat": lat, "lon": lon}]));
    }
    let body = if path.contains("lon=139.69") {
        TOKYO
    } else if path.contains("lon=-118.24") {
        LOS_ANGELES
    } else {
        PARIS
    };
    (200, body.as_bytes().to_vec())
}

/// The day asked is the rabbit's date, matched to the same date over there,
/// east or west.
#[tokio::test]
async fn forecast_day_in_far_time_zone() -> anyhow::Result<()> {
    let fake = Fake::start(real).await?;
    let queries = fake.queries()?;
    let french = answers(Lang::French);
    let tokyo = ask(&queries, "Tokyo dimanche", &french).await;
    assert_eq!(
        tokyo.text,
        "Tokyo (Japon), dimanche 13 décembre : couvert, de 7 à 11 °C."
    );
    let today = ask(&queries, "Tokyo", &french).await;
    assert_eq!(
        today.text,
        "Tokyo (Japon), samedi 12 décembre : très nuageux, de 5 à 14 °C."
    );
    let los_angeles = ask(&queries, "Los Angeles lundi", &french).await;
    assert_eq!(
        los_angeles.text,
        "Los Angeles (États-Unis), lundi 14 décembre : ensoleillé, de 5 à 20 °C."
    );
    Ok(())
}

/// In French, an English description of Météo-France gives way to the kind
/// of sky: « pluie », not "slight rain".
#[tokio::test]
async fn french_answers_keep_french_skies() -> anyhow::Result<()> {
    let fake = Fake::start(real).await?;
    let queries = fake.queries()?;
    let french = answers(Lang::French);
    let rain = ask(&queries, "Paris", &french).await;
    assert_eq!(
        rain.text,
        "Paris (France), samedi 12 décembre : pluie, de 1 à 11 °C."
    );
    // "Cloudy": the picture says (p2: sunny spells).
    let cloudy = ask(&queries, "Paris lundi", &french).await;
    assert_eq!(
        cloudy.text,
        "Paris (France), lundi 14 décembre : ensoleillé, de 8 à 12 °C."
    );
    let english = ask(&queries, "Paris", &answers(Lang::English)).await;
    assert_eq!(
        english.text,
        "Paris (France), Saturday 12 December: rain, from 1 to 11 °C."
    );
    Ok(())
}

/// No turn of the hour for a question without a place, nor for a place
/// known not to exist; one turn a question, not one a request.
#[tokio::test]
async fn rate_limit_not_spent_without_place() -> anyhow::Result<()> {
    let fake = Fake::start(meteofrance).await?;
    let queries = fake.queries()?;
    let french = answers(Lang::French);
    for _ in 0..2 * MAX_PER_HOUR {
        let nowhere = ask(&queries, "/meteo demain", &french).await;
        assert!(nowhere.text.starts_with("La météo n'est pas réglée"));
    }
    // Not found: one turn (two searches), then known.
    for _ in 0..2 * MAX_PER_HOUR {
        let nothing = ask(&queries, "Xyzzyq", &french).await;
        assert_eq!(
            nothing.text,
            "Je ne trouve pas « Xyzzyq » chez Météo-France."
        );
    }
    // Found: one turn for the search and the forecast; then the forecast.
    ask(&queries, "Moscou demain", &french).await;
    ask(&queries, "Moscou demain", &french).await;
    assert_eq!(searches(&fake).len(), 3, "{:?}", fake.requests());
    let mut left = 0;
    while queries.take_turn().is_ok() {
        left += 1;
    }
    assert_eq!(left, MAX_PER_HOUR - 3);
    Ok(())
}

#[test]
fn names_shown() {
    let found = |name: &str| Found {
        place: Place {
            name: name.to_owned(),
            country: "XX".to_owned(),
            admin2: String::new(),
            lat: 0.0,
            lon: 0.0,
        },
        exonym: None,
        elsewhere: None,
    };
    let shown_as = |written: &str, name: &str| {
        let shown = shown(written, &found(name));
        (shown.name, shown.meteofrance)
    };
    let same = |name: &str| (name.to_owned(), None);
    let other = |name: &str, found: &str| (name.to_owned(), Some(found.to_owned()));
    assert_eq!(shown_as("la rochelle", "La Rochelle"), same("La Rochelle"));
    assert_eq!(shown_as("New York", "New York City"), same("New York City"));
    assert_eq!(shown_as("saint malo", "Saint-Malo"), same("Saint-Malo"));
    assert_eq!(shown_as("moscou", "Moscow"), other("Moscou", "Moscow"));
    assert_eq!(shown_as("MOSCOU", "Moscow"), other("MOSCOU", "Moscow"));
    assert_eq!(
        shown_as("aix-en-provence", "Aix"),
        other("Aix-En-Provence", "Aix")
    );
    // Found by its French name: that name.
    let mut london = found("London");
    london.exonym = exonym("londres");
    assert_eq!(shown("londres", &london).name, "Londres");
    assert_eq!(shown("londres", &london).meteofrance, None);
}

#[test]
fn days_written() {
    assert_eq!(
        day_written(Lang::French, date(2026, 12, 1)),
        "mardi 1er décembre"
    );
    assert_eq!(
        day_spoken(Lang::French, date(2026, 12, 1)),
        "mardi premier décembre"
    );
    assert_eq!(
        day_written(Lang::English, date(2027, 8, 1)),
        "Sunday 1 August"
    );
    assert_eq!(day_hint(Lang::French, TODAY, TODAY), "");
    assert_eq!(day_hint(Lang::French, date(2026, 12, 15), TODAY), " mardi");
    assert_eq!(
        day_hint(Lang::English, date(2026, 12, 20), TODAY),
        " on December 20"
    );
}

#[test]
fn degrees_rounded() {
    assert_eq!(degrees(-3.4, false), -3);
    assert_eq!(degrees(-0.4, false), 0);
    assert_eq!(degrees(2.5, false), 3);
    assert_eq!(degrees(-8.0, true), 18);
}

#[test]
fn locales() {
    assert_eq!(Lang::of_locale("en_US"), Lang::English);
    assert_eq!(Lang::of_locale("en_GB"), Lang::English);
    assert_eq!(Lang::of_locale("fr_FR"), Lang::French);
    assert_eq!(Lang::of_locale("fr_BE"), Lang::French);
    // Another language: English, as the prepared voices.
    assert_eq!(Lang::of_locale("de_DE"), Lang::English);
}

/// The rabbit's settings, from a new database then as the cards write them.
#[tokio::test]
#[ignore = "needs PostgreSQL: nabweb-rs/test-web.sh"]
async fn rabbit_settings_postgres() -> anyhow::Result<()> {
    let db = crate::testdb::scratch_database("nabz_test_meteo").await?;
    let new = rabbit(&db).await;
    assert_eq!(new.lang, Lang::French);
    assert!(!new.fahrenheit);
    db.batch_execute(
        "UPDATE nabd_config SET locale = 'en_US' WHERE id = 1; \
         INSERT INTO nabweatherd_config (id) VALUES (1) ON CONFLICT (id) DO NOTHING; \
         UPDATE nabweatherd_config SET unit = 2, location = '{\"name\": \"Brest\", \
         \"country\": \"FR\", \"admin2\": \"29\", \"lat\": 48.39, \"lon\": -4.49}' WHERE id = 1",
    )
    .await?;
    let set = rabbit(&db).await;
    assert_eq!(set.lang, Lang::English);
    assert!(set.fahrenheit);
    assert_eq!(set.place.map(|place| place.name).as_deref(), Some("Brest"));
    Ok(())
}

/// Twenty `/pluie` in a row: Météo-France asked once (the answer kept ten
/// minutes, shared with the Weather service).
#[tokio::test]
async fn rain_asked_once_for_twenty() -> anyhow::Result<()> {
    let fake = Fake::start(|_| {
        let now = jiff::Timestamp::now().as_second();
        let body = json!({"position": {"rain_product_available": 1},
                          "forecast": [{"dt": now - 60, "rain": 1}, {"dt": now + 240, "rain": 3}]});
        (200, body.to_string().into_bytes())
    })
    .await?;
    let queries = fake.queries()?;
    for _ in 0..20 {
        let hour = queries.rain((48.39, -4.49)).await?;
        assert!(hour.shower.is_some());
    }
    assert_eq!(fake.requests().len(), 1);
    assert!(
        fake.requests()[0].starts_with("/rain?"),
        "{:?}",
        fake.requests()
    );
    Ok(())
}
