//! The scheduled messages, in the card of the messages (new in nabz 1.8):
//! a text this rabbit says later, at a date and time chosen here, and the
//! list of those waiting, whoever asked (this page, Telegram, Nostr). nabz
//! prepares their voices in advance and says them (src/scheduled); the
//! card only writes the table `nabmessagesd_scheduled`, shows whether each
//! voice is ready, and sends a reload (the actions of the card of the
//! messages: `schedule`, `unschedule`).
//!
//! Without a message server (or while it does not answer), the rabbit
//! prepares the voices itself (1.23): a message written to this rabbit in
//! the card (`send`) is then one « as soon as ready » ([`as_ready`]), said
//! once the rabbit has prepared its voice, a few minutes later; not ready
//! within [`nabvoices::READY_WITHIN`], its line says it was not said, until
//! nabz deletes it a day later (src/scheduled: `given_up`).

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp, ToSpan, Zoned};
use nabvoices::{
    ASKED_BY_NOSTR, ASKED_BY_TELEGRAM, ASKED_BY_WEB, MAX_SCHEDULED, MAX_TEXT, Refusal, Tone,
};
use nabweb_settings::sleep::{self, SleepSchedule, SleepTimes};
use tokio_postgres::Client;

use crate::app::{App, AppError, form_id};
use crate::dates;
use crate::i18n::{Lang, interpolate};
use crate::pages::clock::{ClockConfig, Times};
use crate::pages::messages::{
    Outcome, VoiceMaker, WRITE_THE_MESSAGE, one_row, tone_of_field, typed_text, voice_maker,
    voice_status,
};

/// The voices nabz prepares first, at any time, when the rabbit prepares
/// them itself: those due within two days, as nabz (src/messages/prepare.rs:
/// `URGENT`).
const URGENT: SignedDuration = SignedDuration::from_hours(48);

/// A scheduled message in the list.
pub struct Item {
    pub id: i32,
    pub when: String,
    pub text: String,
    /// The label of its tone, but for the normal one.
    pub tone: Option<&'static str>,
    pub origin: String,
    /// Its voice: [`voice_status`].
    pub voice: &'static str,
    /// What its line warns of instead, its voice not ready ([`warning`]).
    pub late: Option<&'static str>,
}

/// What the line of a message whose voice is not `ready` warns of, `now`.
/// With a time `at`: not ready the day before, the rabbit may only ring a
/// chime (the same rule as the warning sent by Telegram or Nostr). « As
/// soon as ready » (`at`: when it was written): not said, its voice not
/// ready within [`nabvoices::READY_WITHIN`] (nabz gave it up); or longer
/// than twice `queue`, the time the rabbit takes for the voices « as soon
/// as ready » written up to it (more than what the card announced).
fn warning(
    ready: bool,
    as_ready: bool,
    at: Timestamp,
    created_at: Timestamp,
    queue: Duration,
    now: Timestamp,
) -> Option<&'static str> {
    let after = |wait: SignedDuration| at.checked_add(wait).is_ok_and(|end| now >= end);
    if ready {
        None
    } else if !as_ready {
        (now >= nabvoices::warning_from(at, created_at)).then_some(
            "Not ready yet: if it is still missing at that time, the rabbit only rings a chime. Check that the rabbit is connected to the Internet.",
        )
    } else if after(nabvoices::READY_WITHIN) {
        Some("Not said: the rabbit could not prepare its voice.")
    } else if SignedDuration::try_from(queue * 2).is_ok_and(after) {
        Some("Longer than expected: the rabbit has not finished preparing its voice yet.")
    } else {
        None
    }
}

/// What the card shows of the scheduled messages.
pub struct Section {
    pub items: Vec<Item>,
    /// A form only when someone makes the voices, and room for one more.
    pub voice_maker: VoiceMaker,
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
        // Never for the card, which has its own reason ([`schedule`]): the
        // commands of nabz, which need a server.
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

/// The scheduled messages not said yet, the soonest first (those « as soon
/// as ready » at the time they were written). `voice_maker`: who prepares
/// the voices (nobody: the form closed).
pub async fn section(
    app: &App,
    db: &Client,
    lang: Lang,
    voice_maker: VoiceMaker,
) -> Result<Section, AppError> {
    let zone = dates::rabbit_zone(&app.settings.timezone_file);
    let voices = app.voices_dir();
    let now = Timestamp::now();
    let rows = db
        .query(
            "SELECT s.id, s.text::text, s.tone::text, s.at, s.created_at, s.asked_by::text, \
             coalesce(a.name, h.name)::text, s.as_ready, s.said \
             FROM nabmessagesd_scheduled s \
             LEFT JOIN nabtelegramd_account a ON s.asked_by = $1::text || a.chat_id \
             LEFT JOIN nabwarrend_human h ON s.asked_by = $2::text || h.public_key \
             WHERE NOT s.said OR s.as_ready ORDER BY s.at, s.id",
            &[&ASKED_BY_TELEGRAM, &ASKED_BY_NOSTR],
        )
        .await?;
    let mut items = Vec::with_capacity(rows.len());
    // The time of the voices « as soon as ready » up to this row, said ones
    // included (the rabbit prepared them before), each text once.
    let (mut queue, mut counted) = (Duration::ZERO, HashSet::new());
    for row in rows {
        let text: String = row.try_get(1)?;
        // The column is checked: never another name.
        let tone = Tone::from_name(row.try_get::<_, &str>(2)?).unwrap_or_default();
        let at: Timestamp = row.try_get(3)?;
        let created_at: Timestamp = row.try_get(4)?;
        let asked_by: &str = row.try_get(5)?;
        let as_ready: bool = row.try_get(7)?;
        if as_ready && counted.insert(nabvoices::key(&text, tone)) {
            queue += nabvoices::local_estimate(text.chars().count(), tone);
        }
        if row.try_get(8)? {
            continue; // said: only counted
        }
        let ready = nabvoices::prepared(&voices, &text, tone);
        items.push(Item {
            id: row.try_get(0)?,
            when: if as_ready {
                lang.t("As soon as its voice is ready").to_owned()
            } else {
                dates::format(lang, at.to_zoned(zone.clone()).datetime(), "l j F, H:i")
            },
            tone: (!tone.is_normal()).then(|| lang.t(tone.label())),
            origin: origin(lang, asked_by, row.try_get(6)?),
            voice: voice_status(ready, voice_maker),
            late: warning(ready, as_ready, at, created_at, queue, now),
            text,
        });
    }
    Ok(Section {
        full: items.len() >= MAX_SCHEDULED,
        items,
        voice_maker,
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
    let maker = voice_maker(app, db).await?;
    if !maker.exists() {
        return Ok(Outcome::Refused(maker.waiting_note(&lang)));
    }
    let local = at.to_zoned(zone);
    // Read before the message is added: after the commit, an error would
    // make the page say « failed » for a message scheduled, and a new try
    // would schedule it twice.
    let schedule = rabbit_sleep(db).await;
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
    if let Err(refusal) = add(app, text, tone, at, false).await? {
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

/// Adds the message `text` of the card (`asked_by` web) in `tone` at `at`,
/// `as_ready` or not; its id, or why not. As nabz schedules (src/scheduled:
/// add): counted and added under the lock of the table, on a connection of
/// its own.
async fn add(
    app: &App,
    text: &str,
    tone: Tone,
    at: Timestamp,
    as_ready: bool,
) -> Result<Result<i32, Refusal>, AppError> {
    let max = i64::try_from(MAX_SCHEDULED).unwrap_or(i64::MAX);
    let mut own = app.db.dedicated().await?;
    let transaction = own.transaction().await?;
    transaction.batch_execute(nabvoices::SCHEDULE_LOCK).await?;
    let row = transaction
        .query_one(
            nabvoices::SCHEDULE,
            &[
                &text,
                &tone.as_str(),
                &at,
                &ASKED_BY_WEB,
                &max,
                &max,
                &as_ready,
            ],
        )
        .await?;
    transaction.commit().await?;
    Ok(nabvoices::scheduled(row.try_get(0)?, row.try_get(1)?))
}

/// The sleep of the rabbit by the Clock card; unreadable (logged): None,
/// no warning, as without a clock.
async fn rabbit_sleep(db: &Client) -> Option<SleepSchedule> {
    match ClockConfig::load(db).await {
        Ok(clock) => Some(sleep_schedule(&clock)),
        Err(error) => {
            tracing::warn!("clock unreadable, no sleep warning: {error:#}");
            None
        }
    }
}

/// The minutes announced for voices prepared in about `total`: rounded up
/// to five minutes, five at least (« in about 5 minutes »).
fn announced_minutes(total: Duration) -> u64 {
    total.as_secs().div_ceil(5 * 60).max(1) * 5
}

/// Action `send` when the rabbit prepares the voices itself (`maker`):
/// `text` in `tone`, written to this rabbit only, said as soon as the
/// rabbit has prepared its voice (a row `as_ready`, at the time it is
/// written; nabz says it, src/scheduled). Else, why not yet.
pub async fn as_ready(
    app: &App,
    db: &Client,
    lang: Lang,
    maker: VoiceMaker,
    text: &str,
    tone: Tone,
) -> Result<Outcome, AppError> {
    if !maker.by_rabbit() {
        return Ok(Outcome::Refused(interpolate(
            lang.t(
                "Rabbit's voice: %(state)s. Once it is ready, you can write to your rabbit here.",
            ),
            &[("state", &maker.state(lang).1)],
        )));
    }
    write_as_ready(app, db, lang, text, tone).await
}

/// About how long before the rabbit has prepared the voice of `text` in
/// `tone`, `now`: nothing if it is there already (said at the next look of
/// nabz); else its own time, and that of the voices nabz prepares before,
/// not there yet, each text once: the messages « as soon as ready » still
/// waiting, and those with a time within [`URGENT`] (rather too much: some
/// come after it). A voice being prepared is not known: not counted.
async fn time_to_prepare(
    app: &App,
    db: &Client,
    text: &str,
    tone: Tone,
    now: Timestamp,
) -> Result<Duration, AppError> {
    let voices = app.voices_dir();
    if nabvoices::prepared(&voices, text, tone) {
        return Ok(Duration::ZERO);
    }
    let mut total = nabvoices::local_estimate(text.chars().count(), tone);
    let mut counted = HashSet::from([nabvoices::key(text, tone)]);
    let waiting = db
        .query(
            "SELECT text::text, tone::text, at, as_ready FROM nabmessagesd_scheduled \
             WHERE NOT said",
            &[],
        )
        .await?;
    for row in waiting {
        let text: &str = row.try_get(0)?;
        let tone = Tone::from_name(row.try_get::<_, &str>(1)?).unwrap_or_default();
        let at: Timestamp = row.try_get(2)?;
        let before = if row.try_get(3)? {
            at.checked_add(nabvoices::READY_WITHIN)
                .is_ok_and(|end| now < end)
        } else {
            now.checked_add(URGENT).is_ok_and(|limit| at <= limit)
        };
        if before
            && counted.insert(nabvoices::key(text, tone))
            && !nabvoices::prepared(&voices, text, tone)
        {
            total += nabvoices::local_estimate(text.chars().count(), tone);
        }
    }
    Ok(total)
}

/// [`as_ready`], the rabbit's voice ready.
async fn write_as_ready(
    app: &App,
    db: &Client,
    lang: Lang,
    text: &str,
    tone: Tone,
) -> Result<Outcome, AppError> {
    let Ok(text) = nabvoices::sayable(text) else {
        return Ok(Outcome::Refused(refusal_text(lang, Refusal::BadText)));
    };
    let now = Timestamp::now();
    let total = time_to_prepare(app, db, text, tone, now).await?;
    let schedule = rabbit_sleep(db).await;
    if let Err(refusal) = add(app, text, tone, now, true).await? {
        return Ok(Outcome::Refused(refusal_text(lang, refusal)));
    }
    let notice = if total.is_zero() {
        lang.t("The rabbit got the message. It will say it in a moment.")
            .to_owned()
    } else {
        interpolate(
            lang.t("The rabbit got the message. It will say it in about %(minutes)s minutes."),
            &[("minutes", &announced_minutes(total).to_string())],
        )
    };
    // Asleep when its voice is ready: said at the wake-up.
    let zone = dates::rabbit_zone(&app.settings.timezone_file);
    let ready_at = SignedDuration::try_from(total)
        .ok()
        .and_then(|total| now.checked_add(total).ok())
        .unwrap_or(now)
        .to_zoned(zone);
    let wakeup = schedule
        .as_ref()
        .and_then(|schedule| wakeup_after(schedule, &ready_at));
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
    one_row(
        db,
        lang,
        form_id(form),
        "DELETE FROM nabmessagesd_scheduled WHERE id = $1 AND NOT said",
        "Scheduled message deleted.",
        // Gone already: said meanwhile, or deleted from another page.
        "This message is no longer in the list: it was said or deleted meanwhile.",
    )
    .await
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
            card.contains("Rabbit's voice: not downloaded yet"),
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

    /// The warnings of a line whose voice is not there: « as soon as ready »,
    /// longer than twice the time of its queue, then not said after a day;
    /// with a time, from the day before (`warning_from`); none once ready.
    #[test]
    fn warnings_of_a_line() -> anyhow::Result<()> {
        let written: Timestamp = "2026-12-12T21:00:00Z".parse()?;
        let queue = Duration::from_secs(10 * 60);
        let after = |minutes: i64| written + SignedDuration::from_mins(minutes);
        let as_ready =
            |ready, minutes| warning(ready, true, written, written, queue, after(minutes));
        assert_eq!(as_ready(false, 19), None);
        assert!(as_ready(false, 20).is_some_and(|said| said.starts_with("Longer than expected")));
        assert!(as_ready(false, 24 * 60 - 1).is_some_and(|said| said.starts_with("Longer")));
        assert!(as_ready(false, 24 * 60).is_some_and(|said| said.starts_with("Not said")));
        assert_eq!(as_ready(true, 24 * 60), None);
        let at = after(3 * 24 * 60);
        let timed = |minutes| warning(false, false, at, written, queue, after(minutes));
        assert_eq!(timed(24 * 60), None);
        assert!(timed(2 * 24 * 60).is_some_and(|said| said.starts_with("Not ready yet")));
        assert_eq!(warning(true, false, at, written, queue, at), None);
        Ok(())
    }

    /// Rounded up to five minutes, five at least.
    #[test]
    fn minutes_announced() {
        let minutes = |secs| announced_minutes(Duration::from_secs(secs));
        assert_eq!(minutes(0), 5);
        assert_eq!(minutes(300), 5);
        assert_eq!(minutes(301), 10);
        assert_eq!(minutes(3600), 60);
        // A message of 100 characters: a little under 6 minutes.
        let hundred = nabvoices::local_estimate(100, Tone::Normal);
        assert_eq!(announced_minutes(hundred), 10);
        assert_eq!(announced_minutes(hundred * 2), 15);
    }

    /// Without a message server, « Write to my rabbit »: while the rabbit's
    /// voice is not there, the reason (and what was typed kept); once there,
    /// a message « as soon as ready » (the card's only), the time announced
    /// counting those waiting before whose voice is not made, listed without
    /// a time and without the warning of the day before, deleted as the
    /// others. With a server, the form of the server, unchanged. The System
    /// page says who makes the voice.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn write_to_my_rabbit_postgres() -> anyhow::Result<()> {
        use crate::app::tests::{TestApp, body_text};
        let test = TestApp::with_database(|_| {}).await?;
        let db = test.app.db.client().await?;
        crate::db::set_locale(&db, "en_US").await?;
        db.batch_execute("DELETE FROM nabmessagesd_scheduled")
            .await?;
        let send = |text: &'static str| {
            let test = &test;
            async move {
                let fields = [("action", "send"), ("tone", "calme"), ("text", text)];
                body_text(test.post_form("/nabmessagesd/settings", &fields).await?).await
            }
        };
        let card = body_text(test.get("/nabmessagesd/settings").await?).await?;
        assert!(card.contains("Write to my rabbit"), "{card}");
        assert!(
            card.contains(
                "not downloaded yet: the rabbit will download it as soon as it is online"
            ),
            "{card}"
        );
        assert!(!card.contains("data-action=\"send\""), "{card}");
        let piper = test.app.piper_dir();
        std::fs::create_dir_all(&piper)?;
        let voice = nabvoices::piper_voice("en_US").context("a voice")?;
        let sized =
            |path: std::path::PathBuf, size: u64| std::fs::File::create(path)?.set_len(size);
        sized(voice.part_path(&piper), voice.model.size * 2 / 5 + 1)?;
        let card = send("Coucou").await?;
        assert!(card.contains("downloading (40%)"), "{card}");
        assert!(card.contains("<em>Coucou</em>"), "the text kept: {card}");
        let count = async || -> anyhow::Result<i64> {
            Ok(db
                .query_one("SELECT count(*) FROM nabmessagesd_scheduled", &[])
                .await?
                .try_get(0)?)
        };
        assert_eq!(count().await?, 0);

        sized(voice.model_path(&piper), voice.model.size)?;
        sized(voice.config_path(&piper), voice.config.size)?;
        std::fs::remove_file(voice.part_path(&piper))?;
        let local = nabvoices::local_ready(&piper, "en_US");
        let card = body_text(test.get("/nabmessagesd/settings").await?).await?;
        if local == nabvoices::LocalState::Ready {
            assert!(card.contains("data-action=\"send\""), "{card}");
            assert!(!card.contains("messagesRecipient"), "{card}");
            let card = send("Bonjour").await?;
            assert!(card.contains("The rabbit got the message."), "{card}");
            db.batch_execute("DELETE FROM nabmessagesd_scheduled")
                .await?;
        } else {
            // No espeak-ng where the tests run: its reason.
            assert_eq!(local, nabvoices::LocalState::NoEspeak);
            assert!(
                card.contains(
                    "one part is still missing: the rabbit will install it by itself as soon as it is online"
                ),
                "{card}"
            );
        }

        // Written one after the other: each one waits for those before.
        let hundred = "a".repeat(100);
        let lang = Lang::English;
        let write = async |text: &str| -> anyhow::Result<Outcome> {
            write_as_ready(&test.app, &db, lang, text, Tone::Normal)
                .await
                .map_err(|error| anyhow::anyhow!("{error:?}"))
        };
        let first = write(&hundred).await?;
        assert!(
            notice(&first)
                .starts_with("The rabbit got the message. It will say it in about 10 minutes."),
            "{first:?}"
        );
        let second = write(&format!("{hundred}b")).await?;
        assert!(
            notice(&second).contains("in about 15 minutes"),
            "{second:?}"
        );
        // The voice of the first made: no longer counted.
        let voices = test.app.voices_dir();
        std::fs::create_dir_all(&voices)?;
        std::fs::write(nabvoices::path(&voices, &hundred, Tone::Normal), b"ID3")?;
        let third = write("Hi").await?;
        assert!(notice(&third).contains("in about 10 minutes"), "{third:?}");
        // Its voice there already: said at once.
        let again = write(&hundred).await?;
        assert!(
            notice(&again).starts_with("The rabbit got the message. It will say it in a moment."),
            "{again:?}"
        );
        db.execute(
            "DELETE FROM nabmessagesd_scheduled WHERE text = $1 AND id > (SELECT min(id) \
             FROM nabmessagesd_scheduled WHERE text = $1)",
            &[&hundred],
        )
        .await?;
        let rows = db
            .query(
                "SELECT as_ready, asked_by::text, now() - at < interval '1 minute' \
                 FROM nabmessagesd_scheduled",
                &[],
            )
            .await?;
        assert_eq!(rows.len(), 3);
        for row in rows {
            let saved: (bool, &str, bool) = (row.try_get(0)?, row.try_get(1)?, row.try_get(2)?);
            assert_eq!(saved, (true, "web", true));
        }
        let card = body_text(test.get("/nabmessagesd/settings").await?).await?;
        assert_eq!(
            card.matches("As soon as its voice is ready").count(),
            3,
            "{card}"
        );
        assert_eq!(card.matches("Voice ready").count(), 1, "{card}");
        let waiting = if local == nabvoices::LocalState::Ready {
            "The rabbit prepares the voice itself…"
        } else {
            "Voice not ready yet"
        };
        assert_eq!(card.matches(waiting).count(), 2, "{card}");
        assert!(!card.contains("Not ready yet"), "{card}");
        let id: i32 = db
            .query_one(
                "SELECT id FROM nabmessagesd_scheduled WHERE text = 'Hi'",
                &[],
            )
            .await?
            .try_get(0)?;
        let fields = [("action", "unschedule"), ("id", &id.to_string()[..])];
        let card = body_text(test.post_form("/nabmessagesd/settings", &fields).await?).await?;
        assert!(card.contains("Scheduled message deleted."), "{card}");
        assert_eq!(count().await?, 2);

        crate::db::set_locale(&db, "fr_FR").await?;
        let page = body_text(test.get("/system-info/").await?).await?;
        assert!(page.contains("Voix du lapin"), "{page}");
        // The voice of its language: the French one, not there (only the
        // English one is).
        assert!(
            page.contains("pas encore téléchargée : le lapin la téléchargera dès qu&#39;il"),
            "{page}"
        );

        // With a server: its form, whatever the rabbit's voice.
        db.execute(
            "UPDATE nabmessagesd_config SET server_url = 'http://127.0.0.1:9', token = 'jeton'",
            &[],
        )
        .await?;
        crate::db::set_locale(&db, "en_US").await?;
        let card = send("Par le serveur").await?;
        assert!(card.contains("Choose a rabbit in the “To” list."), "{card}");
        assert_eq!(count().await?, 2);
        let page = body_text(test.get("/system-info/").await?).await?;
        assert!(page.contains("prepared by the message server"), "{page}");

        // The server does not answer for hours (nabz's mark): the rabbit
        // prepares the voices, and « Write to my rabbit » writes to itself.
        std::fs::write(piper.join(nabvoices::SERVER_QUIET), b"")?;
        let card = body_text(test.get("/nabmessagesd/settings").await?).await?;
        let page = body_text(test.get("/system-info/").await?).await?;
        if local == nabvoices::LocalState::Ready {
            assert!(card.contains("Write to my rabbit"), "{card}");
            assert!(card.contains("Send to the rabbit"), "{card}");
            assert!(!card.contains("messagesRecipient"), "{card}");
            assert!(page.contains("prepared by the rabbit"), "{page}");
            let card = send("Par le lapin").await?;
            assert!(card.contains("The rabbit got the message."), "{card}");
            assert_eq!(count().await?, 3);
        } else {
            assert!(card.contains("Write to a rabbit"), "{card}");
            assert!(page.contains("one part is still missing"), "{page}");
        }
        Ok(())
    }

    /// The notice of an outcome done (warned or not: the rabbit may sleep
    /// when the test runs).
    fn notice(outcome: &Outcome) -> &str {
        match outcome {
            Outcome::Done(Some(text)) | Outcome::Warned(text) => text,
            _ => "",
        }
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
