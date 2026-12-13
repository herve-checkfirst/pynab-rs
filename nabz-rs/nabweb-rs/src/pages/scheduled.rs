//! The scheduled messages, in the card of the messages (new in nabz 1.8):
//! a text this rabbit says later, at a date and time chosen here, and the
//! list of those waiting, whoever asked (this page, Telegram, Nostr). nabz
//! prepares their voices in advance and says them (src/scheduled); the
//! card only writes the table `nabmessagesd_scheduled`, shows whether each
//! voice is ready, and sends a reload (the actions of the card of the
//! messages: `schedule`, `unschedule`).

use std::collections::HashMap;

use jiff::Timestamp;
use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;
use nabvoices::{
    ASKED_BY_NOSTR, ASKED_BY_TELEGRAM, ASKED_BY_WEB, MAX_SCHEDULED, MAX_TEXT, Refusal, Tone,
};
use tokio_postgres::Client;

use crate::app::{App, AppError};
use crate::dates;
use crate::i18n::{Lang, interpolate};
use crate::pages::messages::{Outcome, tone_of_field, voice_enrolled, voice_status};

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
        Refusal::BadText => interpolate(
            lang.t("Please write a message (%(max)s characters at most)."),
            &[("max", &MAX_TEXT.to_string())],
        ),
        Refusal::Past => lang.t("That time has already passed.").to_owned(),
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
pub async fn schedule(
    app: &App,
    db: &Client,
    lang: Lang,
    form: &HashMap<String, String>,
) -> Result<Outcome, AppError> {
    let field = |name: &str| form.get(name).map_or("", String::as_str);
    let zone = dates::rabbit_zone(&app.settings.timezone_file);
    let Some(at) = instant(field("date"), field("time"), &zone) else {
        return Ok(Err(lang.t("Please choose a date and a time.").to_owned()));
    };
    let Some(tone) = tone_of_field(field("tone").trim()) else {
        return Ok(Err(lang.t("Unknown tone.").to_owned()));
    };
    let text = match nabvoices::schedulable(field("scheduled_text"), at, Timestamp::now()) {
        Ok(text) => text,
        Err(refusal) => return Ok(Err(refusal_text(lang, refusal))),
    };
    if !voice_enrolled(db).await? {
        return Ok(Err(refusal_text(lang, Refusal::NoVoiceServer)));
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
        return Ok(Err(refusal_text(lang, refusal)));
    }
    let when = dates::format(lang, at.to_zoned(zone).datetime(), "l j F, H:i");
    Ok(Ok(Some(interpolate(
        lang.t("Scheduled: the rabbit will say it on %(when)s."),
        &[("when", &when)],
    ))))
}

/// Action `unschedule`: deletes the message `id` of the form, if not said
/// yet (whoever asked it: the card sees every one).
pub async fn unschedule(db: &Client, form: &HashMap<String, String>) -> Result<Outcome, AppError> {
    let id = form.get("id").and_then(|id| id.trim().parse::<i32>().ok());
    if let Some(id) = id {
        db.execute(
            "DELETE FROM nabmessagesd_scheduled WHERE id = $1 AND NOT said",
            &[&id],
        )
        .await?;
    }
    Ok(Ok(None))
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert!(card.contains("That time has already passed."), "{card}");
        let card = schedule(tomorrow.to_string(), "", "Coucou").await?;
        assert!(card.contains("Please choose a date and a time."), "{card}");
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

    #[test]
    fn refusals_in_french() {
        let french = |refusal| refusal_text(Lang::French, refusal);
        assert_eq!(french(Refusal::Past), "C'est déjà passé.");
        assert_eq!(
            french(Refusal::Full),
            "20 messages attendent déjà : supprimez-en un pour en programmer un autre."
        );
        assert_eq!(
            french(Refusal::BadText),
            "Saisissez un message (300 caractères au plus)."
        );
    }
}
