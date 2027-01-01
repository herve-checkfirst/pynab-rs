//! Tests of the scheduled messages: the decisions (pure, the time given),
//! the packets, and against the database (`_postgres`:
//! nabweb-rs/test-web.sh) the service with a fake nabd and the access of
//! the commands.

use std::time::Duration;

use tokio::io::{AsyncBufReadExt, BufReader};

use super::*;
use nabvoices::MAX_SCHEDULED_EACH;

fn paris() -> TimeZone {
    TimeZone::get("Europe/Paris").unwrap_or(TimeZone::UTC)
}

/// A local time in Paris ("2026-12-12 09:00").
fn at(local: &str) -> Timestamp {
    local
        .parse::<jiff::civil::DateTime>()
        .and_then(|time| time.to_zoned(paris()))
        .map(|zoned| zoned.timestamp())
        .unwrap_or_default()
}

fn row(id: i32, local: &str, said: bool) -> Scheduled {
    Scheduled {
        id,
        text: format!("Message {id}"),
        tone: Tone::Normal,
        at: at(local),
        said,
        as_ready: false,
    }
}

/// No voice is ready (the rows with a time do not ask).
fn no_voice(_: &Scheduled) -> bool {
    false
}

fn ids(decision: &Decision) -> Vec<i32> {
    match decision {
        Decision::Drop(ids) => ids.clone(),
        Decision::Say(due) => due.iter().map(|row| row.id).collect(),
        Decision::Sleep(_) | Decision::Idle => Vec::new(),
    }
}

/// `rows` once `decision` is carried out, as [`serve`] does.
fn carry_out(rows: &mut Vec<Scheduled>, decision: &Decision) {
    match decision {
        Decision::Drop(gone) => rows.retain(|row| !gone.contains(&row.id)),
        Decision::Say(due) => {
            let said: Vec<i32> = due.iter().map(|row| row.id).collect();
            for row in rows.iter_mut().filter(|row| said.contains(&row.id)) {
                row.said = true;
            }
        }
        Decision::Sleep(_) | Decision::Idle => {}
    }
}

/// The clock set forward past several times: those of days gone by are
/// deleted without a word, those of today said at once, in order.
#[test]
fn clock_jump_forward_says_today_drops_older() {
    let mut rows = vec![
        row(1, "2026-12-11 09:00", false),
        row(2, "2026-12-12 09:00", false),
        row(3, "2026-12-12 08:00", false),
        row(4, "2026-12-10 20:00", true),
        row(5, "2026-12-13 09:00", false),
    ];
    let now = at("2026-12-12 15:00");
    let first = decide(&rows, now, &paris(), no_voice);
    assert!(matches!(first, Decision::Drop(_)));
    assert_eq!(ids(&first), [1, 4]);
    // Carried out on a copy of its ids: the decision borrows the rows.
    let first = Decision::Drop(ids(&first));
    carry_out(&mut rows, &first);
    let second = decide(&rows, now, &paris(), no_voice);
    assert!(matches!(second, Decision::Say(_)));
    assert_eq!(ids(&second), [3, 2]);
}

/// Said, then the clock set back before its time: never said again.
#[test]
fn said_once_even_with_clock_set_back() {
    let mut rows = vec![row(1, "2026-12-12 09:00", false)];
    let decision = decide(&rows, at("2026-12-12 09:00"), &paris(), no_voice);
    assert_eq!(ids(&decision), [1]);
    let said = Decision::Say(vec![&rows[0]]);
    let mut after = rows.clone();
    carry_out(&mut after, &said);
    rows = after;
    for back in ["2026-12-12 08:59", "2026-12-11 09:00", "2026-12-12 09:00"] {
        let decision = decide(&rows, at(back), &paris(), no_voice);
        assert!(
            matches!(decision, Decision::Sleep(_)),
            "{back}: {decision:?}"
        );
    }
}

#[test]
fn two_at_the_same_minute_said_in_order() {
    let rows = vec![
        row(7, "2026-12-12 09:00", false),
        row(3, "2026-12-12 09:00", false),
        row(5, "2026-12-12 09:00", false),
    ];
    assert_eq!(
        ids(&decide(&rows, at("2026-12-12 09:00"), &paris(), no_voice)),
        [3, 5, 7]
    );
}

/// Said at 23:00 while the rabbit sleeps: nabd may play it until 23:59:59
/// of that day, not the next day; the chime too.
#[test]
fn said_while_asleep_expires_at_end_of_its_day() -> Result<()> {
    let late = at("2026-12-12 23:00");
    assert_eq!(expiration(late, &paris()), at("2026-12-12 23:59:59"));
    assert_eq!(
        expiration(at("2026-12-12 00:00"), &paris()),
        at("2026-12-12 23:59:59")
    );
    // The night of the change to summer time: the day is 23 hours long.
    assert_eq!(
        expiration(at("2026-03-29 01:30"), &paris()),
        at("2026-03-29 23:59:59")
    );
    let chime = chime_packet(expiration(late, &paris()))?;
    assert_eq!(chime["type"], "command");
    assert_eq!(chime["expiration"], "2026-12-12T22:59:59+00:00");
    assert_eq!(chime["sequence"][0]["audio"], json!([CHIME]));
    assert_eq!(
        chime["sequence"][0]["choreography"],
        json!(ears_and_lights().data_uri()?)
    );
    Ok(())
}

/// Said yesterday: deleted today, not said again; then nothing to do.
#[test]
fn nothing_resent_next_day() {
    let mut rows = vec![row(1, "2026-12-12 21:00", true)];
    let now = at("2026-12-13 00:00");
    let decision = decide(&rows, now, &paris(), no_voice);
    assert_eq!(decision, Decision::Drop(vec![1]));
    carry_out(&mut rows, &Decision::Drop(vec![1]));
    assert_eq!(decide(&rows, now, &paris(), no_voice), Decision::Idle);
    // One second before midnight, it is still kept (nabd may play it).
    let rows = vec![row(1, "2026-12-12 21:00", true)];
    assert_eq!(
        decide(&rows, at("2026-12-12 23:59:59"), &paris(), no_voice),
        Decision::Sleep(at("2026-12-13 00:00"))
    );
}

/// The sleep ends at the first time to say, or at the end of the day of
/// one said (to delete it), the sooner of them.
#[test]
fn sleeps_until_the_next_time() {
    let now = at("2026-12-12 10:00");
    let rows = vec![
        row(1, "2026-12-14 09:00", false),
        row(2, "2026-12-13 07:30", false),
        row(3, "2026-12-12 09:00", true),
    ];
    assert_eq!(
        decide(&rows, now, &paris(), no_voice),
        Decision::Sleep(at("2026-12-13 00:00"))
    );
    assert_eq!(
        decide(&rows[..2], now, &paris(), no_voice),
        Decision::Sleep(at("2026-12-13 07:30"))
    );
    assert_eq!(decide(&[], now, &paris(), no_voice), Decision::Idle);
}

/// A message « as soon as ready », written at `local`.
fn as_ready(id: i32, local: &str, said: bool) -> Scheduled {
    Scheduled {
        as_ready: true,
        ..row(id, local, said)
    }
}

/// « As soon as ready »: said once its voice is there, whatever the time;
/// until then, a look every READY_LOOK; not ready within a day, given up
/// (never said, no chime, no warning), kept a day more for the card, then
/// deleted; said, kept a day more for nabd.
#[test]
fn as_ready_said_once_its_voice_is_there() {
    let written = "2026-12-12 21:55";
    let rows = vec![
        as_ready(1, written, false),
        row(2, "2026-12-13 09:00", false),
    ];
    let now = at("2026-12-12 22:10");
    assert_eq!(
        decide(&rows, now, &paris(), no_voice),
        Decision::Sleep(now + READY_LOOK)
    );
    let ready = |row: &Scheduled| row.id == 1;
    assert_eq!(ids(&decide(&rows, now, &paris(), ready)), [1]);
    // The next day has come: not deleted with the day, as a row with a time.
    let next_morning = at("2026-12-13 08:00");
    assert_eq!(ids(&decide(&rows, next_morning, &paris(), ready)), [1]);
    // A day after it was written, its voice not there: given up, not said
    // even if its voice comes then; deleted a day later.
    let day_after = at("2026-12-13 21:55");
    assert!(!given_up(&rows[0], at("2026-12-13 21:54:59")));
    assert!(given_up(&rows[0], day_after));
    assert!(!given_up(&as_ready(1, written, true), day_after));
    assert!(!given_up(&rows[1], at("2027-12-13 21:55")));
    assert_eq!(
        decide(&rows[..1], day_after, &paris(), ready),
        Decision::Sleep(at("2026-12-14 21:55"))
    );
    assert_eq!(
        decide(&rows[..1], at("2026-12-14 21:55"), &paris(), no_voice),
        Decision::Drop(vec![1])
    );
    // The last look before: a second before, never after.
    let last = at("2026-12-13 21:54:50");
    assert_eq!(
        decide(&rows[..1], last, &paris(), no_voice),
        Decision::Sleep(at("2026-12-13 21:55"))
    );
    // Said: nabd may play it at the wake-up until a day after the wait,
    // then the row goes; meanwhile, no look every thirty seconds.
    let said = [as_ready(1, written, true)];
    assert_eq!(
        row_expiration(&said[0], &paris()),
        at("2026-12-14 21:54:59")
    );
    assert_eq!(
        decide(&said, day_after, &paris(), ready),
        Decision::Sleep(at("2026-12-14 21:55"))
    );
    assert_eq!(
        decide(&said, at("2026-12-14 21:55"), &paris(), ready),
        Decision::Drop(vec![1])
    );
    // A message with a time keeps its day.
    assert_eq!(
        row_expiration(&rows[1], &paris()),
        at("2026-12-13 23:59:59")
    );
}

/// A connection to a fake nabd, and the fake's side of it.
pub(crate) async fn fake_nabd() -> Result<(Nabd, BufReader<tokio::net::TcpStream>)> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?.to_string();
    let (connected, accepted) = tokio::join!(Nabd::connect(&address, &[]), listener.accept());
    let (nabd, _state, _reader) = connected?;
    Ok((nabd, BufReader::new(accepted?.0)))
}

/// The packets sent to the fake nabd within `wait`.
pub(crate) async fn packets(
    fake: &mut BufReader<tokio::net::TcpStream>,
    wait: Duration,
) -> Vec<Value> {
    let mut packets = Vec::new();
    let mut line = String::new();
    while let Ok(Ok(read)) = tokio::time::timeout(wait, fake.read_line(&mut line)).await {
        if read == 0 {
            break;
        }
        packets.extend(serde_json::from_str::<Value>(&line).ok());
        line.clear();
    }
    packets
}

/// The ids of the rows and whether they are said.
async fn states(db: &Client) -> Result<Vec<(i32, bool)>> {
    let rows = db
        .query(
            "SELECT id, said FROM nabmessagesd_scheduled ORDER BY id",
            &[],
        )
        .await?;
    rows.iter()
        .map(|row| Ok((row.try_get(0)?, row.try_get(1)?)))
        .collect()
}

/// Inserts a message at `at` for `asked_by`; its id.
async fn insert(db: &Client, text: &str, at: Timestamp, asked_by: &str) -> Result<i32> {
    let row = db
        .query_one(
            "INSERT INTO nabmessagesd_scheduled (text, at, asked_by) VALUES ($1, $2, $3) \
             RETURNING id",
            &[&text, &at, &asked_by],
        )
        .await?;
    Ok(row.try_get(0)?)
}

/// Before the clock is set, the service says and deletes nothing; once
/// set, it deletes the message of a day gone by, says those due (the one
/// whose voice is ready as a message, the other with the chime) and marks
/// them said.
#[tokio::test]
#[ignore = "needs PostgreSQL: nabweb-rs/test-web.sh"]
async fn nothing_said_before_the_clock_is_set_postgres() -> Result<()> {
    let db = crate::testdb::scratch_database("nabz_programmes_horloge").await?;
    let now = Timestamp::now();
    let old = insert(&db, "Hier", now - SignedDuration::from_hours(49), "web").await?;
    let ready = insert(&db, "Prêt", now - SignedDuration::from_secs(5), "web").await?;
    let missing = insert(&db, "Pas prêt", now - SignedDuration::from_secs(4), "web").await?;
    let later = insert(&db, "Plus tard", now + SignedDuration::from_hours(3), "web").await?;
    let folder = tempfile::tempdir()?;
    std::fs::write(nabvoices::path(folder.path(), "Prêt", Tone::Normal), b"ID3")?;
    let (nabd, mut fake) = fake_nabd().await?;
    let (_reload_sender, reload) = watch::channel(());

    let unset = serve(&db, &nabd, reload.clone(), || false, folder.path());
    let waited = tokio::time::timeout(Duration::from_millis(300), unset).await;
    assert!(waited.is_err(), "the service waits for the clock");
    assert!(
        packets(&mut fake, Duration::from_millis(100))
            .await
            .is_empty()
    );
    assert_eq!(
        states(&db).await?,
        [
            (old, false),
            (ready, false),
            (missing, false),
            (later, false)
        ]
    );

    let set = serve(&db, &nabd, reload, || true, folder.path());
    let waited = tokio::time::timeout(Duration::from_millis(500), set).await;
    assert!(waited.is_err(), "then it sleeps until the next time");
    let sent = packets(&mut fake, Duration::from_millis(100)).await;
    assert_eq!(sent.len(), 2, "{sent:?}");
    assert_eq!(sent[0]["type"], "message");
    assert_eq!(
        sent[0]["body"][0]["audio"],
        json!([nabvoices::resource("Prêt", Tone::Normal)])
    );
    assert_eq!(sent[1]["type"], "command");
    assert_eq!(sent[1]["sequence"][0]["audio"], json!([CHIME]));
    assert_eq!(
        states(&db).await?,
        [(ready, true), (missing, true), (later, false)]
    );
    Ok(())
}

/// Inserts a message « as soon as ready » written `ago` before now; its id.
async fn insert_as_ready(db: &Client, text: &str, ago: SignedDuration) -> Result<i32> {
    let row = db
        .query_one(
            "INSERT INTO nabmessagesd_scheduled (text, at, asked_by, as_ready) \
             VALUES ($1, $2, 'web', true) RETURNING id",
            &[&text, &(Timestamp::now() - ago)],
        )
        .await?;
    Ok(row.try_get(0)?)
}

/// « As soon as ready »: nothing while its voice is missing, said (never
/// the chime) once it is there and the service woken; one not ready after
/// a day is never said, nor wanted by the voices prepared, and deleted a
/// day later. The table refuses one not asked by the card.
#[tokio::test]
#[ignore = "needs PostgreSQL: nabweb-rs/test-web.sh"]
async fn as_ready_said_when_ready_postgres() -> Result<()> {
    let db = crate::testdb::scratch_database("nabz_programmes_des_que_pret").await?;
    let waiting = insert_as_ready(&db, "Coucou", SignedDuration::from_mins(2)).await?;
    let not_said = insert_as_ready(&db, "Pas dit", SignedDuration::from_hours(25)).await?;
    insert_as_ready(&db, "Trop vieux", SignedDuration::from_hours(49)).await?;
    let wanted: Vec<i32> = read(&db).await?.iter().map(|row| row.id).collect();
    assert_eq!(
        wanted,
        [waiting],
        "the given up one has no voice to prepare"
    );
    let refused = db
        .execute(
            "INSERT INTO nabmessagesd_scheduled (text, at, asked_by, as_ready) \
             VALUES ('Non', now(), 'telegram:42', true)",
            &[],
        )
        .await;
    assert!(refused.is_err(), "as_ready is the card's only");
    let folder = tempfile::tempdir()?;
    let (nabd, mut fake) = fake_nabd().await?;
    let (reload_sender, reload) = watch::channel(());
    let service = serve(&db, &nabd, reload, || true, folder.path());
    let test = async {
        tokio::time::sleep(Duration::from_millis(500)).await;
        let sent = packets(&mut fake, Duration::from_millis(100)).await;
        assert!(sent.is_empty(), "{sent:?}");
        assert_eq!(
            states(&db).await?,
            [(waiting, false), (not_said, false)],
            "the old one deleted"
        );
        for text in ["Coucou", "Pas dit"] {
            std::fs::write(nabvoices::path(folder.path(), text, Tone::Normal), b"ID3")?;
        }
        reload_sender.send(())?;
        let sent = packets(&mut fake, Duration::from_millis(500)).await;
        assert_eq!(sent.len(), 1, "{sent:?}");
        assert_eq!(sent[0]["type"], "message");
        assert_eq!(
            sent[0]["body"][0]["audio"],
            json!([nabvoices::resource("Coucou", Tone::Normal)])
        );
        assert_eq!(states(&db).await?, [(waiting, true), (not_said, false)]);
        Ok::<_, anyhow::Error>(())
    };
    tokio::select! {
        served = service => anyhow::bail!("the service stopped: {served:?}"),
        tested = test => tested?,
    }
    Ok(())
}

/// Claimed before said: two services on the same table (or a restart
/// after the claim) never say a message twice.
#[tokio::test]
#[ignore = "needs PostgreSQL: nabweb-rs/test-web.sh"]
async fn claimed_before_said_postgres() -> Result<()> {
    const NAME: &str = "nabz_programmes_reclame";
    let db = crate::testdb::scratch_database(NAME).await?;
    let other = crate::testdb::connect(NAME).await?;
    let id = insert(
        &db,
        "Une fois",
        Timestamp::now() - SignedDuration::from_secs(5),
        "web",
    )
    .await?;
    let folder = tempfile::tempdir()?;
    let (nabd, mut fake) = fake_nabd().await?;
    let (other_nabd, mut other_fake) = fake_nabd().await?;
    let (_reload_sender, reload) = watch::channel(());
    let wait = Duration::from_millis(500);
    let _ = tokio::join!(
        tokio::time::timeout(
            wait,
            serve(&db, &nabd, reload.clone(), || true, folder.path())
        ),
        tokio::time::timeout(
            wait,
            serve(&other, &other_nabd, reload, || true, folder.path())
        ),
    );
    let said = packets(&mut fake, Duration::from_millis(100)).await.len()
        + packets(&mut other_fake, Duration::from_millis(100))
            .await
            .len();
    assert_eq!(said, 1);
    assert_eq!(states(&db).await?, [(id, true)]);
    Ok(())
}

/// Scheduled by a Telegram account removed since: said all the same.
#[tokio::test]
#[ignore = "needs PostgreSQL: nabweb-rs/test-web.sh"]
async fn schedule_of_a_person_removed_is_still_said_postgres() -> Result<()> {
    let db = crate::testdb::scratch_database("nabz_programmes_retire").await?;
    let id = insert(
        &db,
        "Coucou",
        Timestamp::now() - SignedDuration::from_secs(5),
        "telegram:42",
    )
    .await?;
    let folder = tempfile::tempdir()?;
    let (nabd, mut fake) = fake_nabd().await?;
    let (_reload_sender, reload) = watch::channel(());
    let service = serve(&db, &nabd, reload, || true, folder.path());
    let _ = tokio::time::timeout(Duration::from_millis(500), service).await;
    assert_eq!(
        packets(&mut fake, Duration::from_millis(100)).await.len(),
        1
    );
    assert_eq!(states(&db).await?, [(id, true)]);
    Ok(())
}

/// Enrols the rabbit on a message server.
async fn enrol(db: &Client) -> Result<()> {
    db.execute(
        "INSERT INTO nabmessagesd_config (id, server_url, token) \
         VALUES (1, 'https://voix.example.org', 'jeton') \
         ON CONFLICT (id) DO UPDATE SET server_url = excluded.server_url, token = excluded.token",
        &[],
    )
    .await?;
    Ok(())
}

/// The refusals of [`add`]: no voice server, the past (and the other
/// reasons of nabvoices::schedulable), more than MAX_SCHEDULED_EACH
/// waiting for one person (those said do not count).
#[tokio::test]
#[ignore = "needs PostgreSQL: nabweb-rs/test-web.sh"]
async fn schedule_refusals_postgres() -> Result<()> {
    const NAME: &str = "nabz_programmes_refus";
    let db = crate::testdb::scratch_database(NAME).await?;
    let mut own = crate::testdb::connect(NAME).await?;
    let now = Timestamp::now();
    let soon = now + SignedDuration::from_hours(1);
    let mut add_one = async |text: &'static str, at: Timestamp| {
        add(&mut own, text, Tone::Calme, at, "telegram:42", now).await
    };
    assert_eq!(add_one("Coucou", soon).await?, Err(Refusal::NoVoiceServer));
    enrol(&db).await?;
    assert_eq!(add_one("Coucou", now).await?, Err(Refusal::Past));
    assert_eq!(add_one(" ", soon).await?, Err(Refusal::BadText));
    let Ok(first) = add_one(" Coucou ", soon).await? else {
        anyhow::bail!("refused");
    };
    let row = db
        .query_one(
            "SELECT text, tone, asked_by, said, warned FROM nabmessagesd_scheduled WHERE id = $1",
            &[&first],
        )
        .await?;
    let saved: (String, String, String, bool, bool) = (
        row.try_get(0)?,
        row.try_get(1)?,
        row.try_get(2)?,
        row.try_get(3)?,
        row.try_get(4)?,
    );
    assert_eq!(
        saved,
        (
            "Coucou".to_owned(),
            "calme".to_owned(),
            "telegram:42".to_owned(),
            false,
            false
        )
    );
    for _ in 1..MAX_SCHEDULED_EACH {
        assert!(add_one("Encore", soon).await?.is_ok());
    }
    assert_eq!(add_one("Un de trop", soon).await?, Err(Refusal::FullForYou));
    db.execute(
        "UPDATE nabmessagesd_scheduled SET said = true WHERE id = $1",
        &[&first],
    )
    .await?;
    assert!(add_one("À sa place", soon).await?.is_ok());
    Ok(())
}

/// Ten for each person, twenty for all: the card has only the limit of
/// all; once the twenty are taken, everybody is refused « plein »
/// (`Full`), not « plein pour toi ».
#[tokio::test]
#[ignore = "needs PostgreSQL: nabweb-rs/test-web.sh"]
async fn scheduled_limit_per_person_postgres() -> Result<()> {
    const NAME: &str = "nabz_programmes_chacun";
    let db = crate::testdb::scratch_database(NAME).await?;
    enrol(&db).await?;
    let mut own = crate::testdb::connect(NAME).await?;
    let now = Timestamp::now();
    let soon = now + SignedDuration::from_hours(1);
    let lea = "telegram:42";
    let tom = format!("nostr:{}", "ab".repeat(32));
    for _ in 0..MAX_SCHEDULED_EACH {
        assert!(
            add(&mut own, "Léa", Tone::Normal, soon, lea, now)
                .await?
                .is_ok()
        );
    }
    let refused = add(&mut own, "Léa", Tone::Normal, soon, lea, now).await?;
    assert_eq!(refused, Err(Refusal::FullForYou));
    // Tom has his own ten; the card fills the rest.
    assert!(
        add(&mut own, "Tom", Tone::Normal, soon, &tom, now)
            .await?
            .is_ok()
    );
    while states(&db).await?.len() < MAX_SCHEDULED {
        assert!(
            add(&mut own, "Carte", Tone::Normal, soon, "web", now)
                .await?
                .is_ok()
        );
    }
    for asked_by in ["web", tom.as_str(), "telegram:7"] {
        let refused = add(&mut own, "Plein", Tone::Normal, soon, asked_by, now).await?;
        assert_eq!(refused, Err(Refusal::Full), "{asked_by}");
    }
    assert_eq!(states(&db).await?.len(), MAX_SCHEDULED);
    Ok(())
}

/// Many adds at the same instant, each on its connection (nabweb-rs,
/// Telegram, Nostr): the lock keeps the limit, never one more.
#[tokio::test]
#[ignore = "needs PostgreSQL: nabweb-rs/test-web.sh"]
async fn never_more_than_the_limit_at_once_postgres() -> Result<()> {
    const NAME: &str = "nabz_programmes_ensemble";
    let db = crate::testdb::scratch_database(NAME).await?;
    enrol(&db).await?;
    let now = Timestamp::now();
    let soon = now + SignedDuration::from_hours(1);
    for _ in 1..MAX_SCHEDULED {
        insert(&db, "Avant", soon, "web").await?;
    }
    let mut adds = tokio::task::JoinSet::new();
    for _ in 0..6 {
        let mut connection = crate::testdb::connect(NAME).await?;
        adds.spawn(async move {
            add(&mut connection, "Ensemble", Tone::Normal, soon, "web", now).await
        });
    }
    let mut added = 0;
    while let Some(result) = adds.join_next().await {
        match result?? {
            Ok(_) => added += 1,
            Err(refusal) => assert_eq!(refusal, Refusal::Full),
        }
    }
    assert_eq!(added, 1);
    assert_eq!(states(&db).await?.len(), MAX_SCHEDULED);
    Ok(())
}

/// Each sees and cancels only its own messages, not said yet.
#[tokio::test]
#[ignore = "needs PostgreSQL: nabweb-rs/test-web.sh"]
async fn pending_and_unschedule_postgres() -> Result<()> {
    let db = crate::testdb::scratch_database("nabz_programmes_annuler").await?;
    let now = Timestamp::now();
    // The CHECK of asked_by: a whole public key.
    let short_key = insert(&db, "Tard", now + SignedDuration::from_hours(5), "nostr:ab").await;
    assert!(short_key.is_err());
    let me = format!("nostr:{}", "ab".repeat(32));
    let late = insert(&db, "Tard", now + SignedDuration::from_hours(5), &me).await?;
    let soon = insert(&db, "Tôt", now + SignedDuration::from_hours(1), &me).await?;
    let said = insert(&db, "Dit", now - SignedDuration::from_hours(1), &me).await?;
    db.execute(
        "UPDATE nabmessagesd_scheduled SET said = true WHERE id = $1",
        &[&said],
    )
    .await?;
    let theirs = insert(&db, "Autre", now + SignedDuration::from_hours(2), "web").await?;
    let pending: Vec<i32> = pending_of(&db, &me)
        .await?
        .iter()
        .map(|row| row.id)
        .collect();
    assert_eq!(pending, [soon, late]);
    assert!(!unschedule(&db, theirs, &me).await?);
    assert!(!unschedule(&db, said, &me).await?);
    assert!(unschedule(&db, soon, &me).await?);
    assert!(!unschedule(&db, soon, &me).await?);
    assert_eq!(
        states(&db).await?,
        [(late, false), (said, true), (theirs, false)]
    );
    Ok(())
}

/// The warning of the day before: from 24 hours before (never in the
/// first hour after asking), once, only to the messaging service asked,
/// not for a voice ready, a message said, or a time passed.
#[tokio::test]
#[ignore = "needs PostgreSQL: nabweb-rs/test-web.sh"]
async fn warning_once_the_day_before_postgres() -> Result<()> {
    let db = crate::testdb::scratch_database("nabz_programmes_veille").await?;
    let now = Timestamp::now();
    let folder = tempfile::tempdir()?;
    let created = |id: i32, hours: i64| {
        let db = &db;
        async move {
            db.execute(
                "UPDATE nabmessagesd_scheduled SET created_at = $2 WHERE id = $1",
                &[&id, &(now - SignedDuration::from_hours(hours))],
            )
            .await
        }
    };
    let tomorrow = insert(
        &db,
        "Demain",
        now + SignedDuration::from_hours(20),
        "telegram:42",
    )
    .await?;
    created(tomorrow, 48).await?;
    let in_two_days = insert(
        &db,
        "Après",
        now + SignedDuration::from_hours(30),
        "telegram:42",
    )
    .await?;
    created(in_two_days, 48).await?;
    // Asked a moment ago, for in two hours: not yet (the server needs a moment).
    let just_asked = insert(
        &db,
        "Vite",
        now + SignedDuration::from_hours(2),
        "telegram:42",
    )
    .await?;
    let nostr = insert(
        &db,
        "Nostr",
        now + SignedDuration::from_hours(20),
        &format!("nostr:{}", "cd".repeat(32)),
    )
    .await?;
    created(nostr, 48).await?;
    let web = insert(&db, "Web", now + SignedDuration::from_hours(20), "web").await?;
    created(web, 48).await?;
    // Each warning sent is marked done: never again.
    let warned = sent(&db, "telegram:", now, folder.path()).await;
    assert_eq!(warned, [(tomorrow, "telegram:42".to_owned())]);
    assert!(sent(&db, "telegram:", now, folder.path()).await.is_empty());
    let later = now + SignedDuration::from_hours(11);
    let warned = sent(&db, "telegram:", later, folder.path()).await;
    assert_eq!(warned, [(in_two_days, "telegram:42".to_owned())]);
    let nostr_warned = sent(&db, "nostr:", now, folder.path()).await;
    assert_eq!(nostr_warned.len(), 1);
    assert_eq!(nostr_warned[0].0, nostr);
    // « Vite »: warned an hour after it was asked, until its time.
    let passed = now + SignedDuration::from_hours(2);
    assert!(
        sent(&db, "telegram:", passed, folder.path())
            .await
            .is_empty()
    );
    let hour_after = now + SignedDuration::from_mins(61);
    let warned = sent(&db, "telegram:", hour_after, folder.path()).await;
    assert_eq!(warned, [(just_asked, "telegram:42".to_owned())]);
    // The card shows the warning of its own messages (web): never claimed.
    let web_warned: bool = db
        .query_one(
            "SELECT warned FROM nabmessagesd_scheduled WHERE id = $1",
            &[&web],
        )
        .await?
        .try_get(0)?;
    assert!(!web_warned);
    Ok(())
}

/// The warnings due, each sent and marked done: (id, asked_by).
async fn sent(db: &Client, prefix: &str, now: Timestamp, folder: &Path) -> Vec<(i32, String)> {
    let mut sent = Vec::new();
    for warning in warnings_due(db, prefix, now, folder).await {
        warned(db, warning.message.id).await;
        sent.push((warning.message.id, warning.asked_by));
    }
    sent
}

/// A warning that could not be sent is not marked: it is tried again at
/// the next look, then never again once sent.
#[tokio::test]
#[ignore = "needs PostgreSQL: nabweb-rs/test-web.sh"]
async fn warning_not_sent_is_tried_again_postgres() -> Result<()> {
    let db = crate::testdb::scratch_database("nabz_programmes_reessai").await?;
    let now = Timestamp::now();
    let folder = tempfile::tempdir()?;
    let id = insert(
        &db,
        "Demain",
        now + SignedDuration::from_hours(20),
        "telegram:42",
    )
    .await?;
    db.execute(
        "UPDATE nabmessagesd_scheduled SET created_at = now() - interval '2 days'",
        &[],
    )
    .await?;
    // Not sent: not marked.
    assert_eq!(
        warnings_due(&db, "telegram:", now, folder.path())
            .await
            .len(),
        1
    );
    assert_eq!(
        sent(&db, "telegram:", now, folder.path()).await,
        [(id, "telegram:42".to_owned())]
    );
    assert!(sent(&db, "telegram:", now, folder.path()).await.is_empty());
    Ok(())
}

/// A voice ready the day before: nobody warned; a message said: neither.
#[tokio::test]
#[ignore = "needs PostgreSQL: nabweb-rs/test-web.sh"]
async fn no_warning_for_a_ready_voice_postgres() -> Result<()> {
    let db = crate::testdb::scratch_database("nabz_programmes_pret").await?;
    let now = Timestamp::now();
    let folder = tempfile::tempdir()?;
    let ready = insert(
        &db,
        "Prêt",
        now + SignedDuration::from_hours(20),
        "telegram:42",
    )
    .await?;
    let said = insert(
        &db,
        "Dit",
        now + SignedDuration::from_hours(20),
        "telegram:42",
    )
    .await?;
    db.execute(
        "UPDATE nabmessagesd_scheduled SET created_at = now() - interval '2 days', \
         said = (id = $1)",
        &[&said],
    )
    .await?;
    std::fs::write(nabvoices::path(folder.path(), "Prêt", Tone::Normal), b"ID3")?;
    assert!(
        warnings_due(&db, "telegram:", now, folder.path())
            .await
            .is_empty()
    );
    std::fs::remove_file(nabvoices::path(folder.path(), "Prêt", Tone::Normal))?;
    let warned: Vec<i32> = warnings_due(&db, "telegram:", now, folder.path())
        .await
        .iter()
        .map(|warning| warning.message.id)
        .collect();
    assert_eq!(warned, [ready]);
    Ok(())
}
