//! The exquisite corpses (new in 1.25): funny sentences drawn by
//! nabcadavre, said by the rabbit at random moments while it is awake,
//! after a salute of its ears.
//!
//! One path for the voice: the sentences are drawn in advance into
//! `nabcadavred_phrase` (enough for the coming day, and one for « Say one
//! now »), so that their voices are prepared as every other voice said
//! later ([`PHRASES`], in `messages::prepare::wanted`): by the message
//! server, or by the rabbit at night. A sentence whose voice is not ready
//! is not said, and a moment missed by more than [`STALE`] (the rabbit off)
//! is drawn again: no catch-up. [`MAX_FREQUENCY`] sentences a day at most,
//! counted. A sentence said, or no longer fitting the row (another
//! language, a style unchecked, a name removed, the row off), is done
//! (`done_at`); an hour later, it is removed, and its voice with it, never
//! kept in the cache of computed voices (`nabcadavred_voice`: a voice whose
//! sentence is gone, even by hand, is removed at the next round). The row
//! of the Services page is in nabweb-rs (pages/cadavres.rs); /cadavre
//! writes a sentence without any of this ([`draw`]).

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use nabcadavre::{Drawn, Language, MAX_FREQUENCY, Outcome, Style};
use nabweb_settings::sleep::SleepSchedule;
use tokio::sync::watch;
use tokio_postgres::Client;

use super::{clock, random, wait_or_reload};
use crate::nabd::Nabd;

/// The sentences drawn, and whether each is done (said or set aside): the
/// voices to prepare, done ones kept until removed.
pub const PHRASES: &str = "SELECT text, done_at IS NOT NULL FROM nabcadavred_phrase ORDER BY id";

/// A day: the moments are drawn `DAY_SECONDS / frequency` apart on
/// average, a moment while the rabbit sleeps drawn again.
const DAY_SECONDS: f64 = 24.0 * 3600.0;
/// A moment drawn while the rabbit sleeps is drawn again, this many times
/// at most.
const DRAWS: usize = 20;
/// A moment past by more than this (the rabbit off, nabz stopped) is drawn
/// again, nothing said.
const STALE: SignedDuration = SignedDuration::from_hours(1);
/// A sentence said is dropped by nabd if it is not played within this
/// (the rabbit busy)…
const SAID_WITHIN_MINUTES: i64 = 5;
/// … and removed after this: nabd has played it.
const DONE_KEPT_SECONDS: f64 = 3600.0;
/// The voices of a sentence gone are removed again for this long: one
/// that the rabbit was computing then is written later.
const GONE_KEPT_SECONDS: f64 = 24.0 * 3600.0;
/// The longest wait between two rounds.
const ROUND: Duration = Duration::from_secs(3600);
/// A sentence drawn twice (the same text) is drawn again, this many times
/// at most for each one missing.
const TRIES: usize = 5;

/// The row, the names of the family, and the language of the rabbit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    pub enabled: bool,
    /// Sentences a day at most, 0 to [`MAX_FREQUENCY`].
    pub frequency: i32,
    /// At least one (the table checks it).
    pub styles: Vec<Style>,
    pub names: Vec<String>,
    pub language: Language,
    /// The next moment drawn.
    pub next_at: Option<Timestamp>,
    /// The day of the last sentences said at a moment drawn, and how many
    /// were said that day.
    pub said_on: Option<Date>,
    pub said_count: i32,
}

impl Settings {
    /// The sentences to keep ready: the ones of the coming day, and one
    /// for « Say one now »; none when the row is off.
    pub fn stock(&self) -> usize {
        if self.enabled {
            usize::try_from(self.frequency.clamp(0, MAX_FREQUENCY)).unwrap_or(0) + 1
        } else {
            0
        }
    }

    /// A sentence drawn before still fits: the row on, the same language,
    /// its style checked, its name still there.
    fn fits(&self, phrase: &Phrase) -> bool {
        self.enabled
            && phrase.language == self.language.code()
            && Style::from_id(&phrase.style).is_some_and(|style| self.styles.contains(&style))
            && phrase
                .name
                .as_ref()
                .is_none_or(|name| self.names.contains(name))
    }

    /// Fewer sentences said `today` at the moments drawn than the row
    /// allows.
    fn may_say(&self, today: Date) -> bool {
        self.said_on != Some(today) || self.said_count < self.frequency
    }

    /// How many sentences are said `today` with one more.
    fn one_more(&self, today: Date) -> i32 {
        if self.said_on == Some(today) {
            self.said_count.saturating_add(1)
        } else {
            1
        }
    }
}

/// The row, the names of the family, the language of the rabbit.
pub async fn settings(db: &Client) -> Result<Settings> {
    let row = db
        .query_opt(
            "SELECT enabled, frequency, styles, next_at, said_on, said_count \
             FROM nabcadavred_config WHERE id = 1",
            &[],
        )
        .await?;
    let (enabled, frequency, styles, next_at, said_on, said_count) = match row {
        Some(row) => (
            row.try_get(0)?,
            row.try_get(1)?,
            row.try_get::<_, String>(2)?,
            row.try_get(3)?,
            row.try_get(4)?,
            row.try_get(5)?,
        ),
        None => (false, 1, String::new(), None, None, 0),
    };
    let names = db
        .query("SELECT name FROM nabcadavred_name ORDER BY id", &[])
        .await?
        .iter()
        .map(|row| row.try_get(0))
        .collect::<Result<_, _>>()?;
    Ok(Settings {
        enabled,
        frequency,
        styles: Style::parse_list(&styles),
        names,
        language: Language::of(crate::db::french(db).await?),
        next_at,
        said_on,
        said_count,
    })
}

/// A new sentence by the settings (their styles, their names, the language
/// of the rabbit): the one /cadavre writes. None only if the lists of
/// words were broken (tested in nabcadavre).
pub fn draw(settings: &Settings) -> Option<Drawn> {
    nabcadavre::draw(
        settings.language,
        &settings.styles,
        &settings.names,
        fastrand::u64(..),
    )
}

/// The next moment after `now` for `frequency` sentences a day, drawn at
/// random (`random`: uniform in 0..1) while the rabbit is not `asleep`;
/// None for « Never ». The moments are drawn half to one and a half times
/// the mean delay apart (a day divided by `frequency`), a moment while
/// asleep drawn again ([`DRAWS`] times at most, then kept: not said if the
/// rabbit sleeps then).
pub fn next_time(
    frequency: i32,
    now: Timestamp,
    asleep: impl Fn(Timestamp) -> bool,
    mut random: impl FnMut() -> f64,
) -> Option<Timestamp> {
    let frequency = frequency.clamp(0, MAX_FREQUENCY);
    if frequency == 0 {
        return None;
    }
    let mean = DAY_SECONDS / f64::from(frequency);
    let mut drawn = None;
    for _ in 0..DRAWS {
        let at = random::after(now, mean * (0.5 + random()))?;
        if !asleep(at) {
            return Some(at);
        }
        drawn = Some(at);
    }
    drawn
}

/// What a round does with the moment saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Moment {
    /// It has come: a sentence is said (the rabbit awake, fewer said today
    /// than the row allows, one ready), then the next moment drawn.
    Say,
    /// It is to come: waited for.
    Wait(Timestamp),
    /// Another is drawn: none saved, the row or the hours of sleep changed
    /// (`unchanged` false), or it is more than [`STALE`] old.
    Draw,
}

/// What becomes at `now` of the moment `saved`.
fn moment(saved: Option<Timestamp>, now: Timestamp, unchanged: bool) -> Moment {
    match saved {
        Some(saved) if saved <= now && now.duration_since(saved) <= STALE => Moment::Say,
        Some(saved) if saved > now && unchanged => Moment::Wait(saved),
        _ => Moment::Draw,
    }
}

/// A sentence drawn before, not done yet.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Phrase {
    id: i32,
    language: String,
    style: String,
    name: Option<String>,
}

/// Sets aside the sentences that no longer fit, removes the ones done an
/// hour ago, draws the missing ones, and removes the voices of the
/// sentences gone: whether the voices wanted changed (the preparation of
/// the voices is woken).
async fn tidy(db: &Client, folder: &Path, settings: &Settings) -> Result<bool> {
    let undone: Vec<Phrase> = db
        .query(
            "SELECT id, language, style, name FROM nabcadavred_phrase WHERE done_at IS NULL",
            &[],
        )
        .await?
        .iter()
        .map(|row| {
            Ok(Phrase {
                id: row.try_get(0)?,
                language: row.try_get(1)?,
                style: row.try_get(2)?,
                name: row.try_get(3)?,
            })
        })
        .collect::<Result<_, tokio_postgres::Error>>()?;
    let (kept, unfit): (Vec<&Phrase>, Vec<&Phrase>) =
        undone.iter().partition(|phrase| settings.fits(phrase));
    let unfit: Vec<i32> = unfit.iter().map(|phrase| phrase.id).collect();
    if !unfit.is_empty() {
        db.execute(
            "UPDATE nabcadavred_phrase SET done_at = now() WHERE id = ANY($1)",
            &[&unfit],
        )
        .await?;
    }
    let removed = db
        .execute(
            "DELETE FROM nabcadavred_phrase \
             WHERE done_at < now() - make_interval(secs => $1)",
            &[&DONE_KEPT_SECONDS],
        )
        .await?;
    let missing = settings.stock().saturating_sub(kept.len());
    let mut added = 0;
    for _ in 0..missing * TRIES {
        if added == missing {
            break;
        }
        let Some(drawn) = draw(settings) else {
            break;
        };
        let inserted = db
            .execute(
                "INSERT INTO nabcadavred_phrase (text, language, style, name) \
                 VALUES ($1, $2, $3, $4) ON CONFLICT (text) DO NOTHING",
                &[
                    &drawn.text,
                    &settings.language.code(),
                    &drawn.style.id(),
                    &drawn.name,
                ],
            )
            .await?;
        // 0: the same text as another, drawn again.
        if inserted > 0 {
            added += 1;
        }
    }
    remove_gone_voices(db, folder).await?;
    Ok(!unfit.is_empty() || removed > 0 || added > 0)
}

/// Keeps the voices of the sentences in `nabcadavred_voice`, and removes
/// from `folder` those whose sentence is gone (removed here, or by hand),
/// whoever made them, for a day after: a sentence is said once.
async fn remove_gone_voices(db: &Client, folder: &Path) -> Result<()> {
    let keys: Vec<String> = db
        .query("SELECT text FROM nabcadavred_phrase", &[])
        .await?
        .iter()
        .map(|row| Ok(nabvoices::key(row.try_get(0)?, nabvoices::Tone::Normal)))
        .collect::<Result<_, tokio_postgres::Error>>()?;
    db.execute(
        "INSERT INTO nabcadavred_voice (key) SELECT unnest($1::varchar[]) \
         ON CONFLICT (key) DO UPDATE SET gone_at = NULL \
         WHERE nabcadavred_voice.gone_at IS NOT NULL",
        &[&keys],
    )
    .await?;
    let gone = db
        .query(
            "UPDATE nabcadavred_voice SET gone_at = coalesce(gone_at, now()) \
             WHERE NOT key = ANY($1::varchar[]) RETURNING key",
            &[&keys],
        )
        .await?;
    for row in &gone {
        let key: String = row.try_get(0)?;
        for origin in nabvoices::Origin::ALL {
            let path = folder.join(nabvoices::file_name(&key, origin));
            if let Err(error) = std::fs::remove_file(&path)
                && error.kind() != std::io::ErrorKind::NotFound
            {
                tracing::warn!(%error, "exquisite corpses: a voice not removed");
            }
        }
    }
    db.execute(
        "DELETE FROM nabcadavred_voice WHERE gone_at < now() - make_interval(secs => $1)",
        &[&GONE_KEPT_SECONDS],
    )
    .await?;
    Ok(())
}

/// Says the first sentence of `language` not done yet whose voice is
/// ready in `folder`, after the salute of the ears, and marks it done: the
/// sentence said, if there was one.
async fn say_one(
    db: &Client,
    nabd: &Nabd,
    folder: &Path,
    language: Language,
) -> Result<Option<String>> {
    let rows = db
        .query(
            "SELECT id, text FROM nabcadavred_phrase \
             WHERE done_at IS NULL AND language = $1 ORDER BY id",
            &[&language.code()],
        )
        .await?;
    let ears = crate::presence::greeting::ears_and_lights().data_uri()?;
    for row in &rows {
        let (id, text): (i32, String) = (row.try_get(0)?, row.try_get(1)?);
        if super::say_prepared(nabd, folder, &text, SAID_WITHIN_MINUTES, Some(&ears)).await? {
            db.execute(
                "UPDATE nabcadavred_phrase SET done_at = now() WHERE id = $1",
                &[&id],
            )
            .await?;
            return Ok(Some(text));
        }
    }
    Ok(None)
}

/// What became of « Say one now », for the row (`outcome`).
fn outcome(awake: bool, said: bool) -> Outcome {
    match (awake, said) {
        (false, _) => Outcome::Asleep,
        (true, true) => Outcome::Said,
        (true, false) => Outcome::Unready,
    }
}

/// Whether the rabbit sleeps at `at` by `schedule` (the times of the Clock
/// card, not its overrides: a moment later in the day), in `zone`.
fn asleep_by(schedule: SleepSchedule, zone: TimeZone) -> impl Fn(Timestamp) -> bool {
    move |at: Timestamp| schedule.asleep_at(at.to_zoned(zone.clone()).datetime()) == Some(true)
}

pub async fn run(
    db: Arc<Client>,
    nabd: Arc<Nabd>,
    state: watch::Receiver<Option<String>>,
    voices_changed: Arc<watch::Sender<()>>,
    mut reload: watch::Receiver<()>,
) -> Result<()> {
    let folder = crate::climate::voices();
    // The moments are drawn from the clock: wait until it is right (see
    // random::run).
    while !clock::wait_synchronized(&mut reload, clock::synchronized_since_boot).await? {}
    // The row and the hours of sleep as last read: the moment saved is
    // kept while they do not change (at boot too), drawn again when they
    // do.
    let mut known: Option<(bool, i32, SleepSchedule)> = None;
    loop {
        let settings = settings(&db).await?;
        if let Some(asked) =
            super::card_request(&db, "nabcadavred_config", "asked_at", "answered_at").await?
        {
            let awake = super::awake(&state);
            let said = if awake {
                say_one(&db, &nabd, &folder, settings.language).await?
            } else {
                None
            };
            db.execute(
                "UPDATE nabcadavred_config SET answered_at = $1, outcome = $2, said_text = $3 \
                 WHERE id = 1",
                &[&asked, &outcome(awake, said.is_some()).id(), &said],
            )
            .await?;
        }
        let schedule = clock::sleep_schedule(&db).await?;
        let zone = super::rabbit_zone();
        let now = Timestamp::now();
        let today = now.to_zoned(zone.clone()).date();
        let current = (settings.enabled, settings.frequency, schedule);
        let unchanged = known.is_none_or(|known| known == current);
        known = Some(current);
        let next = match moment(settings.next_at, now, unchanged) {
            Moment::Wait(saved) => Some(saved),
            due => {
                let say = due == Moment::Say
                    && settings.enabled
                    && settings.may_say(today)
                    && super::awake(&state);
                if say
                    && say_one(&db, &nabd, &folder, settings.language)
                        .await?
                        .is_some()
                {
                    db.execute(
                        "UPDATE nabcadavred_config SET said_on = $1, said_count = $2 WHERE id = 1",
                        &[&today, &settings.one_more(today)],
                    )
                    .await?;
                }
                if settings.enabled {
                    next_time(
                        settings.frequency,
                        now,
                        asleep_by(schedule, zone),
                        fastrand::f64,
                    )
                } else {
                    None
                }
            }
        };
        if next != settings.next_at {
            db.execute(
                "UPDATE nabcadavred_config SET next_at = $1 WHERE id = 1",
                &[&next],
            )
            .await?;
        }
        if tidy(&db, &folder, &settings).await? {
            voices_changed.send_replace(());
        }
        // Every hour at least: the sentences done are removed in time.
        let wait = next.map_or(ROUND, |next| {
            super::time_until(next, Timestamp::now()).min(ROUND)
        });
        wait_or_reload(&mut reload, Some(wait)).await?;
    }
}

#[cfg(test)]
mod tests;
