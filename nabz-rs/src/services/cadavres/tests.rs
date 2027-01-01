use super::*;
use std::collections::BTreeMap;

fn settings(enabled: bool, frequency: i32) -> Settings {
    Settings {
        enabled,
        frequency,
        styles: Style::ALL.to_vec(),
        names: vec!["Léa".to_owned()],
        language: Language::French,
        next_at: None,
        said_on: None,
        said_count: 0,
    }
}

fn phrase(language: &str, style: &str, name: Option<&str>) -> Phrase {
    Phrase {
        id: 1,
        language: language.to_owned(),
        style: style.to_owned(),
        name: name.map(str::to_owned),
    }
}

fn at(text: &str) -> Timestamp {
    text.parse().unwrap_or_default()
}

#[test]
fn stock_for_the_day_and_now() {
    assert_eq!(settings(false, 3).stock(), 0);
    assert_eq!(settings(true, 0).stock(), 1);
    assert_eq!(settings(true, 1).stock(), 2);
    assert_eq!(settings(true, 3).stock(), 4);
    // Out of the range of the row: bounded.
    assert_eq!(settings(true, 9).stock(), 4);
    assert_eq!(settings(true, -2).stock(), 1);
}

#[test]
fn sentences_that_no_longer_fit() {
    let on = settings(true, 1);
    assert!(on.fits(&phrase("fr", "ad", None)));
    assert!(on.fits(&phrase("fr", "ad", Some("Léa"))));
    assert!(!on.fits(&phrase("en", "ad", None)));
    assert!(!on.fits(&phrase("fr", "ad", Some("Hugo"))));
    assert!(!on.fits(&phrase("fr", "haiku", None)));
    assert!(!settings(false, 1).fits(&phrase("fr", "ad", None)));
    let only_ads = Settings {
        styles: vec![Style::Ad],
        ..on
    };
    assert!(!only_ads.fits(&phrase("fr", "proverb", None)));
}

#[test]
fn outcomes_of_now() {
    assert_eq!(outcome(false, false), Outcome::Asleep);
    assert_eq!(outcome(true, true), Outcome::Said);
    assert_eq!(outcome(true, false), Outcome::Unready);
}

#[test]
fn moments_drawn_while_awake() {
    let now = at("2027-01-01T08:00:00Z");
    let awake = |_: Timestamp| false;
    assert_eq!(next_time(0, now, awake, || 0.5), None);
    assert_eq!(next_time(-1, now, awake, || 0.5), None);
    // Once a day: 12 to 36 hours later, a day on average.
    let hours = |frequency, random| {
        next_time(frequency, now, awake, move || random)
            .map(|next| now.duration_until(next).as_secs() / 3600)
    };
    assert_eq!(hours(1, 0.0), Some(12));
    assert_eq!(hours(1, 0.5), Some(24));
    assert_eq!(hours(1, 1.0), Some(36));
    assert_eq!(hours(3, 0.5), Some(8));
    // Beyond the row: three a day at most.
    assert_eq!(hours(7, 0.5), Some(8));
    // NaN: not before now.
    assert_eq!(hours(1, f64::NAN), Some(0));
    // A moment while asleep (the next 14 hours here) is drawn again…
    let asleep_fourteen_hours = |at: Timestamp| at < now + SignedDuration::from_hours(14);
    let mut draws = [0.0, 0.0, 1.0].into_iter();
    let next = next_time(1, now, asleep_fourteen_hours, || {
        draws.next().unwrap_or(0.0)
    });
    assert_eq!(next, Some(now + SignedDuration::from_hours(36)));
    // … and kept if every draw is.
    let always = |_: Timestamp| true;
    assert!(next_time(1, now, always, || 0.5).is_some());
}

/// The moment saved: said when it comes, waited for, drawn again when the
/// row or the hours of sleep change, or when it passed long ago (the
/// rabbit off for ten hours says nothing on waking).
#[test]
fn what_becomes_of_the_moment() {
    let now = at("2027-01-01T08:00:00Z");
    let minutes = |minutes| now + SignedDuration::from_mins(minutes);
    assert_eq!(moment(None, now, true), Moment::Draw);
    assert_eq!(
        moment(Some(minutes(30)), now, true),
        Moment::Wait(minutes(30))
    );
    assert_eq!(moment(Some(minutes(30)), now, false), Moment::Draw);
    assert_eq!(moment(Some(now), now, true), Moment::Say);
    assert_eq!(moment(Some(minutes(-59)), now, false), Moment::Say);
    assert_eq!(moment(Some(minutes(-61)), now, true), Moment::Draw);
    assert_eq!(moment(Some(minutes(-600)), now, true), Moment::Draw);
}

#[test]
fn sentences_counted_each_day() {
    let today = jiff::civil::date(2027, 1, 1);
    let tomorrow = jiff::civil::date(2027, 1, 2);
    let mut row = settings(true, 2);
    assert!(row.may_say(today));
    assert_eq!(row.one_more(today), 1);
    row.said_on = Some(today);
    row.said_count = 1;
    assert!(row.may_say(today));
    assert_eq!(row.one_more(today), 2);
    row.said_count = 2;
    assert!(!row.may_say(today));
    assert!(row.may_say(tomorrow));
    assert_eq!(row.one_more(tomorrow), 1);
}

/// The sentences said each day of 30 days, as `run` does at each moment
/// drawn: `frequency` a day, the rabbit asleep at the hours (UTC) for
/// which `asleep` holds.
fn thirty_days(frequency: i32, asleep: fn(i8) -> bool) -> BTreeMap<Date, i32> {
    let mut random = fastrand::Rng::with_seed(u64::from(frequency.unsigned_abs()));
    let asleep_at = |at: Timestamp| asleep(at.to_zoned(TimeZone::UTC).hour());
    let start = at("2027-01-04T00:00:00Z");
    let end = start + SignedDuration::from_hours(30 * 24);
    let mut row = settings(true, frequency);
    let mut said = BTreeMap::new();
    let mut now = start;
    while now < end {
        let today = now.to_zoned(TimeZone::UTC).date();
        let next = match moment(row.next_at, now, true) {
            Moment::Wait(saved) => Some(saved),
            due => {
                if due == Moment::Say && row.may_say(today) && !asleep_at(now) {
                    row.said_count = row.one_more(today);
                    row.said_on = Some(today);
                    *said.entry(today).or_default() += 1;
                }
                next_time(frequency, now, asleep_at, || random.f64())
            }
        };
        row.next_at = next;
        let Some(next) = next else { break };
        now = next;
    }
    said
}

/// At most `frequency` sentences a day over 30 days, with or without hours
/// of sleep; and about as many as asked.
#[test]
fn thirty_days_of_sentences() {
    let night: fn(i8) -> bool = |hour| !(7..22).contains(&hour);
    let never: fn(i8) -> bool = |_| false;
    for frequency in [1, 3] {
        for asleep in [night, never] {
            let said = thirty_days(frequency, asleep);
            assert!(said.values().all(|&count| count <= frequency), "{said:?}");
            let total: i32 = said.values().sum();
            assert!(total >= 30 * frequency * 2 / 3, "{frequency}: {total}");
        }
    }
}

/// The sentences of the table, `filter` (a WHERE clause, or nothing).
async fn count(db: &Client, filter: &str) -> anyhow::Result<i64> {
    Ok(db
        .query_one(
            &format!("SELECT count(*) FROM nabcadavred_phrase {filter}"),
            &[],
        )
        .await?
        .try_get(0)?)
}

/// The voices of `text` in `folder`, from the server and from the rabbit.
fn write_voices(folder: &Path, text: &str) -> std::io::Result<()> {
    let key = nabvoices::key(text, nabvoices::Tone::Normal);
    for origin in nabvoices::Origin::ALL {
        std::fs::write(folder.join(nabvoices::file_name(&key, origin)), b"x")?;
    }
    Ok(())
}

/// A sentence of `language` in the table.
async fn one_text(db: &Client, language: &str) -> anyhow::Result<String> {
    Ok(db
        .query_one(
            "SELECT text FROM nabcadavred_phrase WHERE language = $1 LIMIT 1",
            &[&language],
        )
        .await?
        .try_get(0)?)
}

/// The files of `folder`.
fn files(folder: &Path) -> std::io::Result<usize> {
    Ok(std::fs::read_dir(folder)?.count())
}

/// The sentences drawn in advance: the stock of the row, in its language;
/// set aside when they no longer fit; removed an hour after they were
/// done, their voices with them; a voice whose sentence was removed by
/// hand removed at the next round.
#[tokio::test]
#[ignore = "needs PostgreSQL: nabweb-rs/test-web.sh"]
async fn sentences_drawn_in_advance_postgres() -> anyhow::Result<()> {
    let db = crate::testdb::scratch_database("nabz_cadavres").await?;
    let folder = tempfile::tempdir()?;
    // Off by default: nothing drawn.
    let off = super::settings(&db).await?;
    assert_eq!(off.stock(), 0);
    assert!(!tidy(&db, folder.path(), &off).await?);
    assert_eq!(count(&db, "").await?, 0);
    db.batch_execute(
        "UPDATE nabcadavred_config SET enabled = true, frequency = 2, styles = 'ad'; \
         INSERT INTO nabcadavred_name (name) VALUES ('Léa')",
    )
    .await?;
    let on = super::settings(&db).await?;
    assert_eq!(on.styles, [Style::Ad]);
    assert_eq!(on.names, ["Léa"]);
    assert!(tidy(&db, folder.path(), &on).await?);
    assert_eq!(
        count(&db, "WHERE done_at IS NULL AND style = 'ad'").await?,
        3
    );
    // Nothing more to do.
    assert!(!tidy(&db, folder.path(), &on).await?);
    // In English now: the French ones set aside, English ones drawn.
    db.batch_execute("UPDATE nabd_config SET locale = 'en_US'")
        .await?;
    let english = super::settings(&db).await?;
    assert!(tidy(&db, folder.path(), &english).await?);
    assert_eq!(
        count(&db, "WHERE done_at IS NULL AND language = 'en'").await?,
        3
    );
    assert_eq!(
        count(&db, "WHERE done_at IS NOT NULL AND language = 'fr'").await?,
        3
    );
    // An hour later, the ones set aside go, with their voices.
    write_voices(folder.path(), &one_text(&db, "fr").await?)?;
    db.batch_execute(
        "UPDATE nabcadavred_phrase SET done_at = now() - interval '2 hours' \
         WHERE done_at IS NOT NULL",
    )
    .await?;
    assert!(tidy(&db, folder.path(), &english).await?);
    assert_eq!(count(&db, "").await?, 3);
    assert_eq!(files(folder.path())?, 0);
    // A sentence removed by hand: its voices go at the next round, and
    // again for a day (one computed meanwhile).
    let text = one_text(&db, "en").await?;
    write_voices(folder.path(), &text)?;
    db.execute("DELETE FROM nabcadavred_phrase WHERE text = $1", &[&text])
        .await?;
    tidy(&db, folder.path(), &english).await?;
    assert_eq!(files(folder.path())?, 0);
    write_voices(folder.path(), &text)?;
    tidy(&db, folder.path(), &english).await?;
    assert_eq!(files(folder.path())?, 0);
    // The voices of the sentences still there are kept.
    write_voices(folder.path(), &one_text(&db, "en").await?)?;
    tidy(&db, folder.path(), &english).await?;
    assert_eq!(files(folder.path())?, 2);
    // Off: every sentence set aside.
    db.batch_execute("UPDATE nabcadavred_config SET enabled = false")
        .await?;
    assert!(tidy(&db, folder.path(), &super::settings(&db).await?).await?);
    assert_eq!(count(&db, "WHERE done_at IS NULL").await?, 0);
    Ok(())
}
