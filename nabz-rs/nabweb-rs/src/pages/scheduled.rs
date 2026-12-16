//! The scheduled messages, in the card of the messages (new in nabz 1.8):
//! a text this rabbit says later, at a date and time chosen here, and the
//! list of those waiting, whoever asked (this page, Telegram, Nostr). nabz
//! prepares their voices in advance and says them (src/scheduled); the
//! card only writes the table `nabmessagesd_scheduled`, shows whether each
//! voice is ready, and sends a reload (the actions of the card of the
//! messages: `schedule`, `unschedule`).

use std::collections::HashMap;

use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan, Zoned};
use nabvoices::{
    ASKED_BY_NOSTR, ASKED_BY_TELEGRAM, ASKED_BY_WEB, MAX_SCHEDULED, MAX_TEXT, Refusal, Tone,
};
use nabweb_settings::sleep::{self, SleepSchedule, SleepTimes};
use tokio_postgres::Client;

use crate::app::{App, AppError};
use crate::dates;
use crate::i18n::{Lang, interpolate};
use crate::pages::clock::{ClockConfig, Times};
use crate::pages::messages::{
    Outcome, WRITE_THE_MESSAGE, tone_of_field, typed_text, voice_enrolled, voice_status,
};

/// A scheduled message in the list.
pub struct Item {
    pub id: i32,
    pub when: String,
    pub text: String,
    /// The label of its tone, but for the normal one.
    pub tone: Option<&'static str>,
    pub origin: String,
    /// Its voice: [`voice_status`] (ready, preparing, off).
    pub voice: &'static str,
    /// Not ready the day before its time: the rabbit may only ring a
    /// chime (the same rule as the warning sent by Telegram or Nostr).
    pub late: bool,
}

/// What the card shows of the scheduled messages.
pub struct Section {
    pub items: Vec<Item>,
    /// A form only with a message server (the voice), and room for one more.
    pub enrolled: bool,
    pub full: bool,
    /// The first day the date field accepts (`YYYY-MM-DD`).
    pub today: String,
    pub full_note: String,
    pub text_max: usize,
    pub tones: [Tone; 3],
}

/// Who asked a message (`asked_by`), `name` the account or the person of
/// that key if still there.
fn origin(lang: Lang, asked_by: &str, name: Option<&str>) -> String {
    let named = |msgid: &str, removed: &str| match name {
        Some(name) => interpolate(lang.t(msgid), &[("name", name)]),
        None => lang.t(removed).to_owned(),
    };
    if asked_by.starts_with(ASKED_BY_TELEGRAM) {
        named("Telegram: %(name)s", "Telegram (account removed)")
    } else if asked_by.starts_with(ASKED_BY_NOSTR) {
        named("Nostr: %(name)s", "Nostr (person removed)")
    } else {
        lang.t("From this page").to_owned()
    }
}

/// The instant of `date` (`YYYY-MM-DD`) at `time` (`HH:MM`) in `zone`. A
/// time skipped by the change to summer time (02:30) is moved forward by
/// the gap (03:30); a time that comes twice in autumn is the first one.
fn instant(date: &str, time: &str, zone: &TimeZone) -> Option<Timestamp> {
    let date: Date = date.trim().parse().ok()?;
    let time: Time = time.trim().parse().ok()?;
    let zoned = date.to_datetime(time).to_zoned(zone.clone()).ok()?;
    Some(zoned.timestamp())
}

/// The reason of a refusal, for the card.
fn refusal_text(lang: Lang, refusal: Refusal) -> String {
    match refusal {
        Refusal::NoVoiceServer => lang
            .t("Enrol the rabbit on a message server first: it makes the voice of the message.")
            .to_owned(),
        // Empty and too long are refused before (`typed_text`): a NUL
        // character, never typed.
        Refusal::BadText => lang.t(WRITE_THE_MESSAGE).to_owned(),
        Refusal::Past => lang
            .t("This time has already passed: choose a later time, or another day.")
            .to_owned(),
        Refusal::TooFar => lang.t("No more than a year ahead.").to_owned(),
        // FullForYou: never for the card, which has only the limit of all.
        Refusal::Full | Refusal::FullForYou => full_note(lang),
    }
}

fn full_note(lang: Lang) -> String {
    interpolate(
        lang.t("%(max)s messages wait already: delete one to schedule another."),
        &[("max", &MAX_SCHEDULED.to_string())],
    )
}

/// The scheduled messages not said yet, the soonest first.
/// `enrolled`: on a message server (the voices are made, the form open).
pub async fn section(
    app: &App,
    db: &Client,
    lang: Lang,
    enrolled: bool,
) -> Result<Section, AppError> {
    let zone = dates::rabbit_zone(&app.settings.timezone_file);
    let voices = app.settings.data_dir.join(nabvoices::VOICES_DIR);
    let now = Timestamp::now();
    let rows = db
        .query(
            "SELECT s.id, s.text::text, s.tone::text, s.at, s.created_at, s.asked_by::text, \
             coalesce(a.name, h.name)::text \
             FROM nabmessagesd_scheduled s \
             LEFT JOIN nabtelegramd_account a ON s.asked_by = $1::text || a.chat_id \
             LEFT JOIN nabwarrend_human h ON s.asked_by = $2::text || h.public_key \
             WHERE NOT s.said ORDER BY s.at, s.id",
            &[&ASKED_BY_TELEGRAM, &ASKED_BY_NOSTR],
        )
        .await?;
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let text: String = row.try_get(1)?;
        // The column is checked: never another name.
        let tone = Tone::from_name(row.try_get::<_, &str>(2)?).unwrap_or_default();
        let at: Timestamp = row.try_get(3)?;
        let created_at: Timestamp = row.try_get(4)?;
        let asked_by: &str = row.try_get(5)?;
        let ready = nabvoices::path(&voices, &text, tone).exists();
        items.push(Item {
            id: row.try_get(0)?,
            when: dates::format(lang, at.to_zoned(zone.clone()).datetime(), "l j F, H:i"),
            tone: (!tone.is_normal()).then(|| lang.t(tone.label())),
            origin: origin(lang, asked_by, row.try_get(6)?),
            voice: voice_status(ready, enrolled),
            late: !ready && now >= nabvoices::warning_from(at, created_at),
            text,
        });
    }
    Ok(Section {
        full: items.len() >= MAX_SCHEDULED,
        items,
        enrolled,
        today: now.to_zoned(zone).date().to_string(),
        full_note: full_note(lang),
        text_max: MAX_TEXT,
        tones: Tone::ALL,
    })
}

/// Action `schedule`: the message of the form (text, date, time, tone).
/// Refused when the rabbit sleeps at that time until the next day: nabz
/// would never say it (src/scheduled: `expiration`).
pub async fn schedule(
    app: &App,
    db: &Client,
    lang: Lang,
    form: &HashMap<String, String>,
) -> Result<Outcome, AppError> {
    let field = |name: &str| form.get(name).map_or("", String::as_str);
    let zone = dates::rabbit_zone(&app.settings.timezone_file);
    let Some(at) = instant(field("date"), field("time"), &zone) else {
        return Ok(Outcome::Refused(
            lang.t("Choose a date and a time.").to_owned(),
        ));
    };
    let Some(tone) = tone_of_field(field("tone").trim()) else {
        return Ok(Outcome::Refused(lang.t("Unknown tone.").to_owned()));
    };
    let typed = match typed_text(lang, field("scheduled_text")) {
        Ok(typed) => typed,
        Err(refused) => return Ok(refused),
    };
    let text = match nabvoices::schedulable(&typed, at, Timestamp::now()) {
        Ok(text) => text,
        Err(refusal) => return Ok(Outcome::Refused(refusal_text(lang, refusal))),
    };
    if !voice_enrolled(db).await? {
        return Ok(Outcome::Refused(refusal_text(lang, Refusal::NoVoiceServer)));
    }
    let local = at.to_zoned(zone);
    // Read before the message is added: after the commit, an error would
    // make the page say « failed » for a message scheduled, and a new try
    // would schedule it twice. Unreadable: no warning, as without a clock.
    let schedule = match ClockConfig::load(db).await {
        Ok(clock) => Some(sleep_schedule(&clock)),
        Err(error) => {
            tracing::warn!("clock unreadable, no sleep warning: {error:#}");
            None
        }
    };
    let wakeup = schedule
        .as_ref()
        .and_then(|schedule| wakeup_after(schedule, &local));
    if let (Some(schedule), Some(wakeup)) = (&schedule, &wakeup)
        && wakeup.date() != local.date()
    {
        return Ok(Outcome::Refused(asleep_until_the_next_day(
            lang, schedule, &local,
        )));
    }
    // As nabz schedules (src/scheduled: add): counted and added under the
    // lock of the table, on a connection of its own.
    let max = i64::try_from(MAX_SCHEDULED).unwrap_or(i64::MAX);
    let mut own = app.db.dedicated().await?;
    let transaction = own.transaction().await?;
    transaction.batch_execute(nabvoices::SCHEDULE_LOCK).await?;
    let row = transaction
        .query_one(
            nabvoices::SCHEDULE,
            &[&text, &tone.as_str(), &at, &ASKED_BY_WEB, &max, &max],
        )
        .await?;
    transaction.commit().await?;
    if let Err(refusal) = nabvoices::scheduled(row.try_get(0)?, row.try_get(1)?) {
        return Ok(Outcome::Refused(refusal_text(lang, refusal)));
    }
    let notice = interpolate(
        lang.t("Scheduled: the rabbit will say it on %(when)s."),
        &[("when", &dates::format(lang, local.datetime(), "l j F, H:i"))],
    );
    Ok(match wakeup {
        Some(wakeup) => Outcome::Warned(format!("{notice} {}", sleep_warning(lang, &wakeup))),
        None => Outcome::Done(Some(notice)),
    })
}

/// The times of the Clock card, for the rule of the sleep shared with
/// nabz's clock (`nabweb_settings::sleep`). The override of a sleep tag or
/// of /dormir, which lasts only until the next time of the clock, is not
/// counted.
fn sleep_schedule(clock: &ClockConfig) -> SleepSchedule {
    let times = |times: Times| {
        Some(SleepTimes {
            wakeup: (times.wakeup_hour, times.wakeup_min),
            bedtime: (times.sleep_hour, times.sleep_min),
        })
    };
    SleepSchedule {
        per_day: clock.settings_per_day,
        every_day: times(clock.every_day),
        days: clock.days.map(times),
    }
}

/// When the rabbit, asleep at `at`, wakes up: the first minute it is
/// awake, minute after minute as nabz's clock looks (a wake-up at 02:30 on
/// the night the clocks jump from 02:00 to 03:00 is at 03:00). None when
/// awake at `at`, or when no wake-up comes within two days (the times of a
/// day never make a longer sleep).
fn wakeup_after(schedule: &SleepSchedule, at: &Zoned) -> Option<Zoned> {
    let asleep = |at: &Zoned| schedule.asleep_at(at.datetime()) == Some(true);
    if !asleep(at) {
        return None;
    }
    let mut minute = at.clone();
    for _ in 0..2 * 24 * 60 {
        minute = minute.checked_add(1.minute()).ok()?;
        if !asleep(&minute) {
            return Some(minute);
        }
    }
    None
}

/// What the notice adds when the rabbit sleeps at the time of the message,
/// to wake up at `wakeup` the same day: nabz says the message then.
fn sleep_warning(lang: Lang, wakeup: &Zoned) -> String {
    interpolate(
        lang.t("Careful: at that time the rabbit sleeps; it will say it when it wakes up, at %(wakeup)s."),
        &[("wakeup", &dates::format(lang, wakeup.datetime(), "H:i"))],
    )
}

/// The refusal of a message at `at`, when the rabbit sleeps until the next
/// day (the message would expire before): the hours of that day when it is
/// awake.
fn asleep_until_the_next_day(lang: Lang, schedule: &SleepSchedule, at: &Zoned) -> String {
    let clock_time = |(hour, minute): (i32, i32)| format!("{hour:02}:{minute:02}");
    // Asleep at `at`: the day has times.
    let (wakeup, bedtime) = schedule
        .times(sleep::settings_day(at.datetime()))
        .map(|times| (clock_time(times.wakeup), clock_time(times.bedtime)))
        .unwrap_or_default();
    interpolate(
        lang.t("At that time the rabbit sleeps until the next day: it could not say this message. Choose a time between %(wakeup)s and %(bedtime)s."),
        &[("wakeup", &wakeup), ("bedtime", &bedtime)],
    )
}

/// Action `unschedule`: deletes the message `id` of the form, if not said
/// yet (whoever asked it: the card sees every one).
pub async fn unschedule(
    db: &Client,
    lang: Lang,
    form: &HashMap<String, String>,
) -> Result<Outcome, AppError> {
    let id = form.get("id").and_then(|id| id.trim().parse::<i32>().ok());
    let mut deleted = 0;
    if let Some(id) = id {
        deleted = db
            .execute(
                "DELETE FROM nabmessagesd_scheduled WHERE id = $1 AND NOT said",
                &[&id],
            )
            .await?;
    }
    // Gone already: said meanwhile, or deleted from another page.
    Ok(if deleted == 1 {
        Outcome::Done(Some(lang.t("Scheduled message deleted.").to_owned()))
    } else {
        Outcome::Refused(
            lang.t("This message is no longer in the list: it was said or deleted meanwhile.")
                .to_owned(),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::Context;

    fn paris() -> TimeZone {
        TimeZone::get("Europe/Paris").unwrap_or(TimeZone::UTC)
    }

    #[test]
    fn date_and_time_of_the_form() -> anyhow::Result<()> {
        assert_eq!(
            instant("2026-12-14", "09:00", &paris()),
            Some("2026-12-14T08:00:00Z".parse()?)
        );
        assert_eq!(instant("2026-12-14", "", &paris()), None);
        assert_eq!(instant("", "09:00", &paris()), None);
        assert_eq!(instant("2026-02-30", "09:00", &paris()), None);
        assert_eq!(instant("2026-12-14", "25:00", &paris()), None);
        Ok(())
    }

    /// The nights of the changes of time in Paris (2026: March 29 and
    /// October 25): 02:30 does not exist in spring (said at 03:30), comes
    /// twice in autumn (said the first time).
    #[test]
    fn schedule_on_summer_time_night() -> anyhow::Result<()> {
        assert_eq!(
            instant("2026-03-29", "02:30", &paris()),
            Some("2026-03-29T01:30:00Z".parse()?)
        );
        assert_eq!(
            instant("2026-10-25", "02:30", &paris()),
            Some("2026-10-25T00:30:00Z".parse()?)
        );
        Ok(())
    }

    #[test]
    fn origins() {
        let lang = Lang::English;
        assert_eq!(origin(lang, "web", None), "From this page");
        assert_eq!(origin(lang, "telegram:42", Some("Léa")), "Telegram: Léa");
        assert_eq!(
            origin(lang, "telegram:42", None),
            "Telegram (account removed)"
        );
        assert_eq!(origin(Lang::French, "nostr:ab", Some("Tom")), "Nostr : Tom");
        assert_eq!(
            origin(Lang::French, "nostr:ab", None),
            "Nostr (personne retirée)"
        );
    }

    /// The card: greyed without a message server; then the past refused,
    /// a message scheduled, the list (origin, tone, voice, warning of the
    /// day before), the deletion.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn scheduled_form_refuses_the_past() -> anyhow::Result<()> {
        use crate::app::tests::{TestApp, body_text};
        let test = TestApp::with_database(|_| {}).await?;
        std::fs::write(test.directory.path().join("timezone"), "Europe/Paris\n")?;
        let db = test.app.db.client().await?;
        crate::db::set_locale(&db, "en_US").await?;
        db.batch_execute("DELETE FROM nabmessagesd_scheduled")
            .await?;
        let zone = paris();
        let tomorrow = Timestamp::now().to_zoned(zone.clone()).date().tomorrow()?;
        let schedule = |date: String, time: &'static str, text: &'static str| {
            let test = &test;
            async move {
                let fields = [
                    ("action", "schedule"),
                    ("date", date.as_str()),
                    ("time", time),
                    ("tone", "enjoue"),
                    ("scheduled_text", text),
                ];
                body_text(test.post_form("/nabmessagesd/settings", &fields).await?).await
            }
        };
        let card = body_text(test.get("/nabmessagesd/settings").await?).await?;
        assert!(card.contains("No scheduled message."), "{card}");
        assert!(
            card.contains("<fieldset class=\"bare\" disabled>"),
            "{card}"
        );
        let card = schedule(tomorrow.to_string(), "09:00", "Coucou").await?;
        assert!(
            card.contains("Enrol the rabbit on a message server first"),
            "{card}"
        );
        // Enrolled on a server that does not answer (the list of rabbits).
        db.execute(
            "UPDATE nabmessagesd_config SET server_url = 'http://127.0.0.1:9', token = 'jeton'",
            &[],
        )
        .await?;
        let yesterday = tomorrow.yesterday()?.yesterday()?;
        let card = schedule(yesterday.to_string(), "09:00", "Coucou").await?;
        assert!(
            card.contains("This time has already passed: choose a later time"),
            "{card}"
        );
        // The refusal keeps what was typed, next to « Schedule ».
        assert!(card.contains(">Coucou</textarea>"), "{card}");
        assert!(card.contains("value=\"enjoue\" checked>"), "{card}");
        assert!(
            card.contains(&format!("value=\"{yesterday}\" required>")),
            "{card}"
        );
        let card = schedule(tomorrow.to_string(), "", "Coucou").await?;
        assert!(card.contains("Choose a date and a time."), "{card}");
        let card = schedule(tomorrow.to_string(), "09:00", " Coucou <b> ").await?;
        assert!(
            card.contains("Scheduled: the rabbit will say it on "),
            "{card}"
        );
        let rows = db
            .query(
                "SELECT text::text, tone::text, asked_by::text, at FROM nabmessagesd_scheduled",
                &[],
            )
            .await?;
        assert_eq!(rows.len(), 1);
        let at: Timestamp = rows[0].try_get(3)?;
        assert_eq!(Some(at), instant(&tomorrow.to_string(), "09:00", &zone));
        let saved: (&str, &str, &str) = (
            rows[0].try_get(0)?,
            rows[0].try_get(1)?,
            rows[0].try_get(2)?,
        );
        assert_eq!(saved, ("Coucou <b>", "enjoue", "web"));
        assert!(card.contains("<em>Coucou &#60;b&#62;</em>"), "{card}");
        assert!(card.contains("From this page · Cheerful"), "{card}");
        assert!(card.contains("Voice in preparation…"), "{card}");
        assert!(!card.contains("Not ready yet"), "{card}");
        // At 09:00 the rabbit is awake (the clock by default: 07:00 to
        // 22:00): no warning. At 06:00 it sleeps: the time of its wake up.
        assert!(!card.contains("Careful"), "{card}");
        let card = schedule(tomorrow.to_string(), "06:00", "Debout").await?;
        assert!(
            card.contains("Careful: at that time the rabbit sleeps; it will say it when it wakes up, at 07:00."),
            "{card}"
        );
        assert!(card.contains("class=\"alert warn\""), "{card}");
        db.execute(
            "DELETE FROM nabmessagesd_scheduled WHERE text = 'Debout'",
            &[],
        )
        .await?;
        // At 23:00 it sleeps until the next day: refused, nothing added,
        // what was typed kept.
        let card = schedule(tomorrow.to_string(), "23:00", "Trop tard").await?;
        assert!(
            card.contains("Choose a time between 07:00 and 22:00."),
            "{card}"
        );
        assert!(card.contains(">Trop tard</textarea>"), "{card}");
        let late: i64 = db
            .query_one(
                "SELECT count(*) FROM nabmessagesd_scheduled WHERE text = 'Trop tard'",
                &[],
            )
            .await?
            .try_get(0)?;
        assert_eq!(late, 0);

        // Asked by Telegram two days ago, for in 20 hours, its voice not
        // ready: the warning; then ready.
        db.batch_execute(
            "INSERT INTO nabtelegramd_account (chat_id, name, paired_at) VALUES (42, 'Léa', now()); \
             INSERT INTO nabmessagesd_scheduled (text, at, asked_by, created_at) \
             VALUES ('Bonne nuit', now() + interval '20 hours', 'telegram:42', now() - interval '2 days'), \
             ('Salut', now() + interval '30 hours', 'telegram:7', now());",
        )
        .await?;
        let card = body_text(test.get("/nabmessagesd/settings").await?).await?;
        assert!(card.contains("Telegram: Léa"), "{card}");
        assert!(card.contains("Telegram (account removed)"), "{card}");
        assert_eq!(card.matches("Not ready yet").count(), 1, "{card}");
        let voices = test.directory.path().join(nabvoices::VOICES_DIR);
        std::fs::create_dir_all(&voices)?;
        std::fs::write(nabvoices::path(&voices, "Bonne nuit", Tone::Normal), b"ID3")?;
        let card = body_text(test.get("/nabmessagesd/settings").await?).await?;
        assert!(card.contains("Voice ready"), "{card}");
        assert!(!card.contains("Not ready yet"), "{card}");

        let id: i32 = db
            .query_one(
                "SELECT id FROM nabmessagesd_scheduled WHERE text = 'Salut'",
                &[],
            )
            .await?
            .try_get(0)?;
        let fields = [("action", "unschedule"), ("id", &id.to_string()[..])];
        let card = body_text(test.post_form("/nabmessagesd/settings", &fields).await?).await?;
        assert!(!card.contains("Salut"), "{card}");
        assert!(card.contains("Scheduled message deleted."), "{card}");
        let card = body_text(test.post_form("/nabmessagesd/settings", &fields).await?).await?;
        assert!(card.contains("no longer in the list"), "{card}");
        let left: i64 = db
            .query_one("SELECT count(*) FROM nabmessagesd_scheduled", &[])
            .await?
            .try_get(0)?;
        assert_eq!(left, 2);
        Ok(())
    }

    /// Twenty messages waiting (whoever asked them): the form is refused,
    /// and the table keeps twenty.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn scheduled_form_full_at_twenty_postgres() -> anyhow::Result<()> {
        use crate::app::tests::{TestApp, body_text};
        let test = TestApp::with_database(|_| {}).await?;
        let db = test.app.db.client().await?;
        crate::db::set_locale(&db, "en_US").await?;
        // The card makes its settings row.
        test.get("/nabmessagesd/settings").await?;
        db.batch_execute(
            "DELETE FROM nabmessagesd_scheduled; \
             UPDATE nabmessagesd_config SET server_url = 'http://127.0.0.1:9', token = 'jeton'; \
             INSERT INTO nabmessagesd_scheduled (text, at, asked_by) \
             SELECT 'Avant ' || n, now() + interval '1 day', 'telegram:' || n \
             FROM generate_series(1, 20) n;",
        )
        .await?;
        let tomorrow = Timestamp::now().to_zoned(paris()).date().tomorrow()?;
        let date = tomorrow.to_string();
        let fields = [
            ("action", "schedule"),
            ("date", date.as_str()),
            ("time", "09:00"),
            ("tone", "normal"),
            ("scheduled_text", "Un de trop"),
        ];
        let card = body_text(test.post_form("/nabmessagesd/settings", &fields).await?).await?;
        assert!(card.contains("20 messages wait already"), "{card}");
        let count: i64 = db
            .query_one("SELECT count(*) FROM nabmessagesd_scheduled", &[])
            .await?
            .try_get(0)?;
        assert_eq!(count, 20);
        Ok(())
    }

    /// A wall-clock time in Paris; an ill-written one fails the test.
    fn at(text: &str) -> anyhow::Result<Zoned> {
        Ok(text.parse::<jiff::civil::DateTime>()?.to_zoned(paris())?)
    }

    fn wakeup(clock: &ClockConfig, time: &str) -> anyhow::Result<Option<Zoned>> {
        Ok(wakeup_after(&sleep_schedule(clock), &at(time)?))
    }

    /// The clock by default: awake from 07:00 to 22:00, every day.
    #[test]
    fn wakeup_of_a_sleeping_rabbit() -> anyhow::Result<()> {
        let clock = ClockConfig::default();
        assert_eq!(wakeup(&clock, "2026-12-16T07:30")?, None);
        assert_eq!(wakeup(&clock, "2026-12-16T07:00")?, None);
        assert_eq!(wakeup(&clock, "2026-12-16T21:59")?, None);
        assert_eq!(
            wakeup(&clock, "2026-12-16T06:59")?,
            Some(at("2026-12-16T07:00")?)
        );
        // After midnight: the same day, at 07:00.
        assert_eq!(
            wakeup(&clock, "2026-12-16T00:00")?,
            Some(at("2026-12-16T07:00")?)
        );
        // At bedtime: the next day.
        assert_eq!(
            wakeup(&clock, "2026-12-16T22:00")?,
            Some(at("2026-12-17T07:00")?)
        );
        Ok(())
    }

    /// Times per day: until 3 am, those of the day before; a nap (waking
    /// up after falling asleep in the day); the same time for both: never
    /// asleep. The table of the cases of the rule is in
    /// nabweb_settings::sleep.
    #[test]
    fn wakeup_with_times_per_day() -> anyhow::Result<()> {
        let mut clock = ClockConfig {
            settings_per_day: true,
            ..ClockConfig::default()
        };
        // Saturday (index 5): up at 09:30.
        clock.days[5].wakeup_hour = 9;
        clock.days[5].wakeup_min = 30;
        // 2026-12-19 is a Saturday: at 01:00, Friday's times (asleep until
        // 07:00), then from 03:00 Saturday's (asleep until 09:30).
        assert_eq!(
            wakeup(&clock, "2026-12-19T01:00")?,
            Some(at("2026-12-19T09:30")?)
        );
        // Sunday's nap, from 13:00 to 14:00.
        clock.days[6] = Times {
            wakeup_hour: 14,
            wakeup_min: 0,
            sleep_hour: 13,
            sleep_min: 0,
        };
        assert_eq!(
            wakeup(&clock, "2026-12-20T13:15")?,
            Some(at("2026-12-20T14:00")?)
        );
        assert_eq!(wakeup(&clock, "2026-12-20T15:00")?, None);
        clock.settings_per_day = false;
        clock.every_day.sleep_hour = clock.every_day.wakeup_hour;
        clock.every_day.sleep_min = clock.every_day.wakeup_min;
        assert_eq!(wakeup(&clock, "2026-12-16T03:00")?, None);
        Ok(())
    }

    /// The night the clocks jump from 02:00 to 03:00 (Paris, 2027-03-28):
    /// up at 02:30, an hour that does not exist; nabz's clock sees 03:00
    /// after 01:59, and wakes the rabbit then.
    #[test]
    fn wakeup_on_the_night_of_summer_time() -> anyhow::Result<()> {
        let mut clock = ClockConfig::default();
        clock.every_day.wakeup_hour = 2;
        clock.every_day.wakeup_min = 30;
        let woken = wakeup(&clock, "2027-03-28T01:30")?.context("asleep at 01:30")?;
        assert_eq!(woken.datetime(), "2027-03-28T03:00".parse()?);
        assert_eq!(
            sleep_warning(Lang::English, &woken),
            "Careful: at that time the rabbit sleeps; it will say it when it wakes up, at 03:00."
        );
        Ok(())
    }

    /// The warning says the time of the wake-up; asleep until the next
    /// day, the refusal says when the rabbit is awake.
    #[test]
    fn sleep_warnings() -> anyhow::Result<()> {
        assert_eq!(
            sleep_warning(Lang::French, &at("2026-12-16T07:00")?),
            "Attention : à cette heure le lapin dort ; il le dira à son réveil, à 07:00."
        );
        let mut clock = ClockConfig::default();
        clock.every_day.sleep_hour = 21;
        clock.every_day.sleep_min = 30;
        let refused = asleep_until_the_next_day(
            Lang::French,
            &sleep_schedule(&clock),
            &at("2026-12-16T23:00")?,
        );
        assert_eq!(
            refused,
            "À cette heure le lapin dort jusqu'au lendemain : il ne pourrait pas dire ce \
             message. Choisissez une heure entre 07:00 et 21:30."
        );
        Ok(())
    }

    #[test]
    fn refusals_in_french() {
        let french = |refusal| refusal_text(Lang::French, refusal);
        assert_eq!(
            french(Refusal::Past),
            "Cette heure est déjà passée : choisissez une heure plus tardive, ou un autre jour."
        );
        assert_eq!(
            french(Refusal::Full),
            "20 messages attendent déjà : supprimez-en un pour en programmer un autre."
        );
        assert_eq!(
            french(Refusal::BadText),
            "Écrivez le message que le lapin doit dire."
        );
    }
}
