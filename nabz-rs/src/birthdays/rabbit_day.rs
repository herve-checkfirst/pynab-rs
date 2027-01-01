//! The International Rabbit Day (1.20): its setting (table
//! `nabbirthdayd_rabbit_day`, migration 0027 of nabweb-rs), the last Day
//! its greeting went to the family (1.22, migration 0030), and its glow on
//! the three LEDs of the top all the day long. Its performance is that of
//! the birthdays ([`super::perform`]), its greeting to the family that of
//! the warren (`Signal::RabbitDay`).
//!
//! The glow is an info of nabd, as the weather: nabd shows the infos in
//! turn, none while the rabbit sleeps. The heartbeat (the LED of the
//! bottom) keeps its colour: orange there says a problem of connection.

use std::sync::Arc;

use anyhow::Result;
use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use nabvoices::RabbitDay;
use nabweb_settings::calendar;
use serde_json::{Value, json};
use tokio::sync::watch;
use tokio_postgres::Client;
use tokio_postgres::error::SqlState;

use super::schedule;
use crate::nabd::Nabd;
use crate::services::{clock, info};
use crate::warren::rabbit::CARROT_COLOURS;

/// The info of the glow.
const INFO_ID: &str = "rabbit_day";

/// The setting of the card ([`RabbitDay`]); the default (celebrated, the
/// phrase of the year) without the table (a database not migrated yet) or
/// its row. Any other error is told: never turned back on by it.
pub async fn setting(db: &Client) -> Result<RabbitDay> {
    let row = match db.query_opt(nabvoices::SQL_RABBIT_DAY, &[]).await {
        Ok(row) => row,
        Err(error) if error.code() == Some(&SqlState::UNDEFINED_TABLE) => None,
        Err(error) => return Err(error.into()),
    };
    Ok(match row {
        Some(row) => RabbitDay {
            enabled: row.try_get(0)?,
            phrase: row.try_get(1)?,
        },
        None => RabbitDay::default(),
    })
}

/// The last Rabbit Day the family of the warren was greeted (column
/// `greeted`, migration 0030): kept in the database, so that a restart on
/// the Day does not greet it again.
pub async fn greeted(db: &Client) -> Result<Option<Date>> {
    let row = db
        .query_opt(
            "SELECT greeted FROM nabbirthdayd_rabbit_day WHERE id = 1",
            &[],
        )
        .await?;
    Ok(match row {
        Some(row) => row.try_get(0)?,
        None => None,
    })
}

/// The family greeted on `day` ([`greeted`]).
pub async fn set_greeted(db: &Client, day: Date) -> Result<()> {
    db.execute(
        "UPDATE nabbirthdayd_rabbit_day SET greeted = $1 WHERE id = 1",
        &[&day],
    )
    .await?;
    Ok(())
}

/// The packet of the glow (the carrot at the center, its tops on the
/// sides, the colours of its dance): shown, or taken away.
fn info(shown: bool) -> Value {
    let glow = || {
        let colors = CARROT_COLOURS.map(|(carrot, top)| {
            let (carrot, top) = (String::from(carrot), String::from(top));
            json!({"left": top, "center": carrot, "right": top})
        });
        json!({"tempo": 60, "colors": colors})
    };
    info::packet(INFO_ID, shown.then(glow))
}

/// What the glow shows at `now` (the day of the zone): shown on the Rabbit
/// Day if it is `enabled`; and when to look again, the next midnight.
fn look(now: Timestamp, zone: &TimeZone, enabled: bool) -> (bool, Timestamp) {
    let today: Date = now.to_zoned(zone.clone()).date();
    let shown = enabled && calendar::rabbit_day(today.year()) == Some(today);
    (shown, schedule::next_midnight(now, zone))
}

/// Shows the glow on the Rabbit Day, from midnight to midnight in the zone
/// of the rabbit, once its clock is right; looked at again at each
/// midnight and when the card changes (the Day turned off: taken away).
pub async fn glow(db: Arc<Client>, nabd: Arc<Nabd>, mut reload: watch::Receiver<()>) -> Result<()> {
    // The day is read on the clock: a Pi without a battery boots on
    // another day.
    while !clock::wait_synchronized(&mut reload, clock::synchronized_since_boot).await? {}
    let mut sent = None;
    loop {
        let enabled = setting(&db).await?.enabled;
        let (shown, midnight) = look(Timestamp::now(), &crate::services::rabbit_zone(), enabled);
        if sent != Some(shown) {
            nabd.send(&info(shown)).await?;
            sent = Some(shown);
        }
        tokio::select! {
            () = clock::sleep_until_wall(midnight, Timestamp::now) => {}
            changed = reload.changed() => changed?,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use jiff::civil::Time;

    fn paris() -> TimeZone {
        TimeZone::get("Europe/Paris").unwrap_or(TimeZone::UTC)
    }

    fn at(text: &str) -> Timestamp {
        text.parse::<jiff::civil::DateTime>()
            .ok()
            .and_then(|time| time.to_zoned(paris()).ok())
            .map(|zoned| zoned.timestamp())
            .unwrap_or_else(|| unreachable!("{text}"))
    }

    /// Shown from the midnight of the Day to the next one, in the zone of
    /// the rabbit; never when it is turned off.
    #[test]
    fn glow_of_the_day() {
        let zone = paris();
        assert_eq!(
            look(at("2027-09-24T23:59:59"), &zone, true),
            (false, at("2027-09-25T00:00"))
        );
        assert_eq!(
            look(at("2027-09-25T00:00"), &zone, true),
            (true, at("2027-09-26T00:00"))
        );
        assert_eq!(
            look(at("2027-09-25T23:59:59"), &zone, true),
            (true, at("2027-09-26T00:00"))
        );
        assert_eq!(
            look(at("2027-09-26T00:00"), &zone, true),
            (false, at("2027-09-27T00:00"))
        );
        assert!(!look(at("2027-09-25T12:00"), &zone, false).0);
        // The 5th Saturday of 2028 is not the Day; its 4th is.
        assert!(!look(at("2028-09-30T12:00"), &zone, true).0);
        assert!(look(at("2028-09-23T12:00"), &zone, true).0);
        // The same instant, another day in another zone.
        let montreal = TimeZone::get("America/Montreal").unwrap_or(TimeZone::UTC);
        assert!(!look(at("2027-09-25T03:00"), &montreal, true).0);
    }

    /// The glow on the three LEDs of the top, valid for nabd; taken away
    /// by an info without animation.
    #[test]
    fn packets_of_the_glow() {
        let shown = info(true);
        assert_eq!(shown["info_id"], INFO_ID);
        assert!(nabclient::colours::check_info_colours(&shown["animation"]["colors"]).is_ok());
        assert!(shown["animation"]["tempo"].is_number());
        assert!(info(false).get("animation").is_none());
    }

    /// From midnight to midnight of the Day, 2025 to 2035, in two zones
    /// whose clocks change in September (Santiago, Auckland): shown the
    /// whole day, looked at again at its end, never before; a day of 23
    /// to 25 hours.
    #[test]
    fn glow_from_midnight_to_midnight_far_away() -> anyhow::Result<()> {
        for name in ["America/Santiago", "Pacific/Auckland"] {
            let zone = TimeZone::get(name)?;
            for year in 2025..=2035 {
                let day = calendar::rabbit_day(year).ok_or_else(|| anyhow::anyhow!("{year}"))?;
                let start = schedule::local_timestamp(day, Time::midnight(), &zone)
                    .ok_or_else(|| anyhow::anyhow!("{name} {day}"))?;
                let second = jiff::SignedDuration::from_secs(1);
                let (before, at_start) =
                    (look(start - second, &zone, true), look(start, &zone, true));
                assert_eq!(before, (false, start), "{name} {day}");
                assert!(at_start.0, "{name} {day}");
                let end = at_start.1;
                let hours = end.duration_since(start).as_hours();
                assert!((23..=25).contains(&hours), "{name} {day}: {hours} h");
                assert_eq!(look(end - second, &zone, true), (true, end), "{name} {day}");
                assert!(!look(end, &zone, true).0, "{name} {day}");
            }
        }
        Ok(())
    }

    /// Without the table (a database not migrated): celebrated, the phrase
    /// of the year; then the card's; another error (a column missing) is
    /// told, never turned back on.
    #[tokio::test]
    #[ignore = "PostgreSQL: nabweb-rs/test-web.sh"]
    async fn setting_postgres() -> Result<()> {
        let db = crate::testdb::scratch_database("nabz_rabbit_day").await?;
        assert_eq!(setting(&db).await?, RabbitDay::default());
        db.execute(
            "UPDATE nabbirthdayd_rabbit_day SET enabled = false, phrase = 'Coucou'",
            &[],
        )
        .await?;
        assert_eq!(
            setting(&db).await?,
            RabbitDay {
                enabled: false,
                phrase: "Coucou".to_owned()
            }
        );
        db.execute(
            "ALTER TABLE nabbirthdayd_rabbit_day RENAME COLUMN phrase TO old",
            &[],
        )
        .await?;
        assert!(setting(&db).await.is_err());
        db.execute("DELETE FROM nabbirthdayd_rabbit_day", &[])
            .await?;
        db.execute(
            "ALTER TABLE nabbirthdayd_rabbit_day RENAME COLUMN old TO phrase",
            &[],
        )
        .await?;
        assert_eq!(setting(&db).await?, RabbitDay::default());
        db.execute("DROP TABLE nabbirthdayd_rabbit_day", &[])
            .await?;
        assert_eq!(setting(&db).await?, RabbitDay::default());
        Ok(())
    }
}
