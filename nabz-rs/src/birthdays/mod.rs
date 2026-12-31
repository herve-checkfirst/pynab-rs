//! Birthdays (replaces the Python daemon nabbirthdayd).
//!
//! On each birthday, at the times of its settings card, the rabbit says the
//! wish (a voice prepared in advance: `messages::prepare`) and sings. The card
//! (nabweb-rs): a change, or "Sing now!", sends SIGUSR1 to nabz
//! (systemctl kill).
//!
//! Since 1.17, the anniversary of the wedding (in the warren, or on
//! Mastodon) is sung as one more birthday, with the melody of the wedding
//! and its ceremony instead of the song ([`wishes::anniversary`]). Since
//! 1.20, the International Rabbit Day too ([`wishes::rabbit_day`]), with
//! the dance of the carrot, and a greeting to the family of the warren on
//! its day ([`rabbit_day`]: its setting, its glow).

pub mod rabbit_day;
pub mod schedule;
pub mod wishes;

use std::sync::Arc;

use anyhow::Result;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde_json::{Value, json};
use tokio::sync::watch;
use tokio_postgres::Client;

use crate::choreographies::{Library, Usage};
use crate::nabd::Nabd;
use crate::services::{clock, data_path, wait_or_reload};
use crate::warren::{Asks, NotGiven, protocol::Signal};
use schedule::{Birthday, Feast};
use wishes::Wish;

/// Song shipped with nabsurprised (nabd looks into every service's sounds).
const BIRTHDAY_SONG: &str = "nabsurprised/birthday/*.mp3";
const CHOREOGRAPHY: &str = "urn:x-chor:streaming";
/// The melody of the wedding (that of the warren and of Mastodon), played
/// before the wish of an anniversary of the wedding.
const WEDDING_SONG: &str = "nabmastodond/proposal_accepted.mp3";
/// The sound of the International Rabbit Day, after its phrase: the carrot
/// of the original Nabaztag, in French only (the other languages: a breath).
const RABBIT_DAY_SOUND: &str = "nabsurprised/carrot/*.mp3;nabsurprised/respirations/*.mp3";

/// The birthdays and their wishes, the anniversary of the wedding and the
/// International Rabbit Day if the card celebrates it, the next ones from
/// `today` (the phrase of the Day is that of its year). The columns
/// `voice_*` of the table are those of 1.7, which prepared the wishes
/// here: kept for a return to it, no longer read nor written. The default
/// wish is in the language of the rabbit (French if its locale is unknown,
/// as pynab).
pub(crate) async fn read_wishes(db: &Client, today: jiff::civil::Date) -> Result<Vec<Wish>> {
    let locale = crate::db::locale(db).await?;
    let default_wish = nabvoices::default_wish(&locale);
    let french = nabvoices::is_french(&locale);
    let rows = db
        .query(
            "SELECT month, day, name, wish FROM nabbirthdayd_birthday",
            &[],
        )
        .await?;
    let mut wishes = rows
        .iter()
        .map(|row| {
            Ok(Wish {
                month: i8::try_from(row.try_get::<_, i32>(0)?).unwrap_or(0),
                day: i8::try_from(row.try_get::<_, i32>(1)?).unwrap_or(0),
                name: row.try_get(2)?,
                wish: row.try_get(3)?,
                default_wish,
                feast: Feast::Birth,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    wishes.extend(anniversaries(db, today, french).await?);
    let setting = rabbit_day::setting(db).await?;
    if setting.enabled {
        wishes.extend(wishes::rabbit_day(today, french, &setting.phrase));
    }
    Ok(wishes)
}

/// The anniversary of the wedding of this rabbit (1.17), for the next
/// one from `today`: one spouse only, in the warren or else on Mastodon
/// ([`nabpresence::warren::SQL_WEDDING`]); its day in the zone of this
/// rabbit.
async fn anniversaries(
    db: &Client,
    today: jiff::civil::Date,
    french: bool,
) -> Result<Option<Wish>> {
    let Some(row) = db.query_opt(nabpresence::warren::SQL_WEDDING, &[]).await? else {
        return Ok(None);
    };
    let (me, spouse): (String, String) = (row.try_get(0)?, row.try_get(1)?);
    let at: i64 = row.try_get(2)?;
    let Ok(at) = Timestamp::from_millisecond(at) else {
        return Ok(None);
    };
    let wedding = at.to_zoned(crate::services::rabbit_zone()).date();
    Ok(wishes::anniversary(&me, &spouse, wedding, today, french))
}

fn instant(moment: Timestamp) -> i64 {
    moment.as_second()
}

fn moment(instant: i64) -> Timestamp {
    Timestamp::from_second(instant).unwrap_or_default()
}

/// Exact value of `next_performance` once `decision` is saved: unchanged
/// when it is the saved performance (Django writes microseconds: "Sing
/// now!"), whole seconds when nabz wrote it. Clearing the row after the
/// performance must compare with this exact value.
fn stored_when(
    saved_when: Option<Timestamp>,
    saved: &Option<(i64, Vec<String>)>,
    decision: &Option<(i64, Vec<String>)>,
) -> Option<Timestamp> {
    if decision == saved {
        saved_when
    } else {
        decision.as_ref().map(|(when, _)| moment(*when))
    }
}

/// Greets the family of the warren (to every other member, without a
/// text): on the Rabbit Day, once that day (`greeted`), the first time it
/// is celebrated on its day (not « Try now » another day). Without a
/// family, nobody to greet: done for that day. A session of the warren not
/// ready (the warren off, or not connected yet), or a gift to a member a
/// moment ago: tried again at the next singing time of the day. The
/// greeting is only a bonus: `greeted` is kept in memory, a restart on the
/// Day may greet once more (the family plays one greeting in 20 hours).
fn greet(asks: &Asks, greeted: &mut Option<jiff::civil::Date>, day: Option<jiff::civil::Date>) {
    let Some(day) = day.filter(|day| *greeted != Some(*day)) else {
        return;
    };
    let given = asks.gift(Signal::RabbitDay, None);
    match given {
        Ok(()) => tracing::info!("rabbit day: family greeted"),
        Err(why) => tracing::debug!(?why, "rabbit day: family not greeted"),
    }
    if done(given) {
        *greeted = Some(day);
    }
}

/// Is the greeting done for the day, once asked: sent, or nobody to greet?
fn done(given: Result<(), NotGiven>) -> bool {
    matches!(given, Ok(()) | Err(NotGiven::Stranger))
}

/// The day of `when` if the Rabbit Day is sung then, on its day.
fn rabbit_day_sung(
    names: &[String],
    wishes: &[Wish],
    when: i64,
    zone: &TimeZone,
) -> Option<jiff::civil::Date> {
    let date = schedule::local_date(when, zone)?;
    wishes
        .iter()
        .any(|wish| {
            wish.feast == Feast::RabbitDay && names.contains(&wish.name) && wish.celebrated_on(date)
        })
        .then_some(date)
}

/// Sings at the scheduled times; greets the family on the Rabbit Day
/// (`asks`, those of the warren).
pub async fn run(
    db: Arc<Client>,
    nabd: Arc<Nabd>,
    mut reload: watch::Receiver<()>,
    asks: Asks,
) -> Result<()> {
    // The times are read on the clock: wait until it is right. Without a
    // battery, the Pi boots hours or days off; a time computed then would
    // be sung at the wrong hour, twice, or never once the clock is set.
    while !clock::wait_synchronized(&mut reload, clock::synchronized_since_boot).await? {}
    // The last performance sung: never again, even with the clock set back.
    let mut played = None;
    // The last Rabbit Day the family was greeted (with several singing
    // times, once).
    let mut greeted = None;
    loop {
        let row = db
            .query_opt(
                "SELECT times, next_performance, next_names FROM nabbirthdayd_config WHERE id = 1",
                &[],
            )
            .await?;
        let (times, saved_when, saved_names): (String, Option<Timestamp>, Option<Value>) = match row
        {
            Some(row) => (row.try_get(0)?, row.try_get(1)?, row.try_get(2)?),
            None => ("09:00".to_owned(), None, None),
        };
        let names: Vec<String> = saved_names
            .and_then(|names| serde_json::from_value(names).ok())
            .unwrap_or_default();
        let saved = saved_when.map(|when| (instant(when), names));
        let zone = crate::services::rabbit_zone();
        let now = Timestamp::now();
        let wishes = read_wishes(&db, now.to_zoned(zone.clone()).date()).await?;
        let birthdays: Vec<Birthday> = wishes
            .iter()
            .map(|wish| Birthday {
                month: wish.month,
                day: wish.day,
                name: wish.name.clone(),
                feast: wish.feast,
            })
            .collect();
        let now = now.as_second();
        let decision = schedule::due_or_next(
            saved.clone(),
            &birthdays,
            &schedule::parse_times(&times),
            now,
            played,
            &zone,
        );
        let stored = stored_when(saved_when, &saved, &decision);
        if decision != saved {
            let names = decision.as_ref().map(|(_, names)| json!(names));
            db.execute(
                "UPDATE nabbirthdayd_config SET next_performance = $1, next_names = $2 WHERE id = 1",
                &[&stored, &names],
            )
            .await?;
        }
        match decision {
            None => wait_or_reload(&mut reload, None).await?,
            Some((when, _)) if when > now => {
                // By the wall clock: a jump of it moves the time with it.
                tokio::select! {
                    () = clock::sleep_until_wall(moment(when), Timestamp::now) => {}
                    changed = reload.changed() => changed?,
                }
            }
            Some((when, names)) => {
                perform(&nabd, when, &names, &wishes, &zone).await?;
                played = Some(when);
                greet(
                    &asks,
                    &mut greeted,
                    rabbit_day_sung(&names, &wishes, when, &zone),
                );
                // Played: forget it, unless "Sing now!" saved another one meanwhile.
                db.execute(
                    "UPDATE nabbirthdayd_config SET next_performance = NULL, next_names = NULL \
                     WHERE id = 1 AND next_performance = $1",
                    &[&stored],
                )
                .await?;
            }
        }
    }
}

/// Says the wishes and sings. If the rabbit is asleep, it sings when it
/// wakes up, until the end of the day of the scheduled time.
async fn perform(
    nabd: &Nabd,
    when: i64,
    names: &[String],
    wishes: &[Wish],
    zone: &TimeZone,
) -> Result<()> {
    let date = schedule::local_date(when, zone).unwrap_or_default();
    let expiration = schedule::end_of_day(moment(when), zone);
    let (sequence, sings) = sequence(names, wishes, date, &data_path(nabvoices::VOICES_DIR))?;
    let mut packet = json!({
        "type": "command",
        "sequence": sequence,
        "expiration": crate::services::rfc3339(expiration),
    });
    if sings {
        // The choreography chosen for the birthdays: on the song (the first
        // of the sequence), not on the ceremony nor on the carrot.
        Library::default().apply(Usage::Birthday, &mut packet).await;
    }
    nabd.send(&packet).await
}

/// What is played for `names` on `date` (the voices in `folder`): the
/// birthdays (the wishes, then the song), the anniversaries of the
/// wedding (its melody, then the wish), the Rabbit Day (its phrase, then
/// the carrot), in this order; and whether the song is sung.
fn sequence(
    names: &[String],
    wishes: &[Wish],
    date: jiff::civil::Date,
    folder: &std::path::Path,
) -> Result<(Vec<Value>, bool)> {
    // The wishes of each feast apart: a birthday of the same name as the
    // couple is still sung as a birthday.
    let of = |feast: fn(&Feast) -> bool| -> Vec<Wish> {
        wishes
            .iter()
            .filter(|wish| feast(&wish.feast))
            .cloned()
            .collect()
    };
    let born = of(|feast| *feast == Feast::Birth);
    let anniversaries = of(|feast| matches!(feast, Feast::Wedding(_)));
    let rabbit_days = of(|feast| *feast == Feast::RabbitDay);
    let named = |of: &[Wish], name: &String| of.iter().any(|wish| &wish.name == name);
    let names_of = |of: &[Wish]| -> Vec<String> {
        names
            .iter()
            .filter(|name| named(of, name))
            .cloned()
            .collect()
    };
    let weddings = names_of(&anniversaries);
    let rabbit_day = names_of(&rabbit_days);
    // « Sing now! » without a birthday says « test »: a birthday too.
    let birthdays: Vec<String> = names
        .iter()
        .filter(|name| named(&born, name) || !named(wishes, name))
        .cloned()
        .collect();
    let mut sequence = Vec::new();
    if !birthdays.is_empty() {
        let mut audio = wishes::wish_sounds(&birthdays, &born, date, folder);
        audio.push(BIRTHDAY_SONG.to_owned());
        tracing::info!(?birthdays, "happy birthday");
        sequence.push(json!({ "audio": audio, "choreography": CHOREOGRAPHY }));
    }
    if !weddings.is_empty() {
        let mut audio = vec![WEDDING_SONG.to_owned()];
        audio.extend(wishes::wish_sounds(&weddings, &anniversaries, date, folder));
        // No names in the journal: those of the warren are private.
        tracing::info!("happy wedding anniversary");
        sequence.push(json!({
            "audio": audio,
            "choreography": crate::warren::rabbit::ceremony().data_uri()?,
        }));
    }
    if !rabbit_day.is_empty() {
        // The phrase if its voice is ready (none without a message
        // server: the dance only), then the carrot.
        let mut audio = wishes::wish_sounds(&rabbit_day, &rabbit_days, date, folder);
        audio.push(RABBIT_DAY_SOUND.to_owned());
        tracing::info!("happy rabbit day");
        sequence.push(json!({
            "audio": audio,
            "choreography": crate::warren::rabbit::carrot().data_uri()?,
        }));
    }
    Ok((sequence, !birthdays.is_empty()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(text: &str) -> jiff::civil::Date {
        text.parse().unwrap_or_else(|_| unreachable!("{text}"))
    }

    fn lea() -> Wish {
        Wish {
            month: 9,
            day: 25,
            name: "Léa".to_owned(),
            wish: String::new(),
            default_wish: nabvoices::DEFAULT_WISH,
            feast: Feast::Birth,
        }
    }

    /// A birthday on the Rabbit Day: the song, then the carrot, with its
    /// phrase once its voice is ready (without a message server, the
    /// dance only); the song alone takes the choreography of the card.
    #[test]
    fn birthday_and_rabbit_day_in_one_performance() -> Result<()> {
        let day = wishes::rabbit_day(date("2027-01-01"), true, "")
            .ok_or_else(|| anyhow::anyhow!("no day"))?;
        let wishes = vec![lea(), day.clone()];
        let names = vec![day.name.clone(), "Léa".to_owned()];
        let folder = tempfile::tempdir()?;
        let (played, sings) = sequence(&names, &wishes, date("2027-09-25"), folder.path())?;
        assert!(sings);
        assert_eq!(played.len(), 2);
        assert_eq!(played[0]["audio"], json!([BIRTHDAY_SONG]));
        assert_eq!(played[1]["audio"], json!([RABBIT_DAY_SOUND]));
        assert!(
            played[1]["choreography"]
                .as_str()
                .is_some_and(|chor| chor.starts_with("data:"))
        );
        std::fs::write(
            nabvoices::path(folder.path(), &day.text(), nabvoices::Tone::Normal),
            b"",
        )?;
        let (played, sings) = sequence(&names[..1], &wishes, date("2027-09-25"), folder.path())?;
        assert!(!sings, "the Day alone: no song");
        assert_eq!(
            played[0]["audio"],
            json!([
                nabvoices::resource(&day.text(), nabvoices::Tone::Normal),
                RABBIT_DAY_SOUND
            ])
        );
        // The Day turned off (not in the wishes), its name kept for the
        // next performance: sung as a test, a birthday.
        let (played, sings) =
            sequence(&names[..1], &wishes[..1], date("2027-09-25"), folder.path())?;
        assert!(sings);
        assert_eq!(played[0]["audio"], json!([BIRTHDAY_SONG]));
        Ok(())
    }

    /// The family greeted once on the Day, the first time it is sung on
    /// its day: not « Try now » another day, not a birthday of that day;
    /// a warren that does not run (here) greets nobody, and nothing fails.
    #[test]
    fn family_greeted_on_the_day_only() -> Result<()> {
        let zone = TimeZone::get("Europe/Paris")?;
        let day = wishes::rabbit_day(date("2027-01-01"), true, "")
            .ok_or_else(|| anyhow::anyhow!("no day"))?;
        let wishes = vec![lea(), day.clone()];
        let at = |text: &str| {
            schedule::local_instant(date(text), jiff::civil::Time::constant(9, 0, 0, 0), &zone)
                .unwrap_or_default()
        };
        let rabbit = vec![day.name.clone()];
        assert_eq!(
            rabbit_day_sung(&rabbit, &wishes, at("2027-09-25"), &zone),
            Some(date("2027-09-25"))
        );
        assert_eq!(
            rabbit_day_sung(&rabbit, &wishes, at("2027-06-01"), &zone),
            None
        );
        assert_eq!(
            rabbit_day_sung(&["Léa".to_owned()], &wishes, at("2027-09-25"), &zone),
            None
        );
        let asks = Asks::new();
        let mut greeted = None;
        greet(&asks, &mut greeted, None);
        assert_eq!(greeted, None);
        // No session of the warren yet: tried again at the next time.
        greet(&asks, &mut greeted, Some(date("2027-09-25")));
        assert_eq!(greeted, None);
        Ok(())
    }

    /// Done for the day once sent or without a family; tried again when
    /// the warren is not ready or a member had a gift a moment ago.
    #[test]
    fn greeting_tried_again_until_done() {
        let member = nostr::key::Keys::generate().public_key();
        assert!(done(Ok(())));
        assert!(done(Err(NotGiven::Stranger)));
        assert!(!done(Err(NotGiven::NotReady)));
        assert!(!done(Err(NotGiven::Waiting(member))));
    }

    #[test]
    fn moment_conserve_les_microsecondes() {
        // "Sing now!": Django saves the current time, with microseconds.
        let saved_when = Timestamp::new(1_800_000_000, 123_456_000).ok();
        let saved = saved_when.map(|when| (instant(when), vec!["Léa".to_owned()]));
        // Due: the decision is the saved performance, kept as stored.
        assert_eq!(stored_when(saved_when, &saved, &saved.clone()), saved_when);
        // Another decision is written by nabz, in whole seconds.
        let next = Some((1_800_003_600, vec!["Léa".to_owned()]));
        assert_eq!(
            stored_when(saved_when, &saved, &next),
            Timestamp::from_second(1_800_003_600).ok()
        );
        // Same instant, other names: rewritten too.
        let more = Some((1_800_000_000, vec!["Léa".to_owned(), "Tom".to_owned()]));
        assert_eq!(
            stored_when(saved_when, &saved, &more),
            Timestamp::from_second(1_800_000_000).ok()
        );
        assert_eq!(stored_when(saved_when, &saved, &None), None);
    }

    /// The anniversary of the wedding (1.17): none for a Mastodon couple
    /// of before 1.17 (no date kept), then that of the date kept; the
    /// warren first (one spouse only), named in the warren.
    #[tokio::test]
    #[ignore = "PostgreSQL: nabweb-rs/test-web.sh"]
    async fn anniversary_of_the_wedding_postgres() -> Result<()> {
        let db = crate::testdb::scratch_database("nabz_birthdays_wedding").await?;
        let today = Timestamp::now()
            .to_zoned(crate::services::rabbit_zone())
            .date();
        db.batch_execute(
            "UPDATE nabwarrend_config SET name = 'Pompon'; \
             UPDATE nabmastodond_config SET spouse_pairing_state = 'married', \
             spouse_handle = 'eve@example.org', spouse_pairing_date = now() - interval '1 day'",
        )
        .await?;
        assert_eq!(anniversaries(&db, today, true).await?, None);
        db.execute(
            "UPDATE nabwarrend_config SET mastodon_wed_at = 1800000000000",
            &[],
        )
        .await?;
        let wish = anniversaries(&db, today, true).await?;
        assert_eq!(
            wish.as_ref().map(|wish| wish.name.as_str()),
            Some("Pompon et eve")
        );
        let key = "a".repeat(64);
        db.execute(
            "INSERT INTO nabwarrend_member (public_key, name, present, changed_at, role) \
             VALUES ($1, 'Caramel', true, 0, 'spouse')",
            &[&key],
        )
        .await?;
        db.execute("UPDATE nabwarrend_config SET wed_at = 1700000000000", &[])
            .await?;
        let wish = anniversaries(&db, today, false).await?;
        assert_eq!(
            wish.as_ref().map(|wish| (wish.name.as_str(), wish.feast)),
            Some(("Pompon and Caramel", Feast::Wedding(2023)))
        );
        Ok(())
    }
}
