//! Tests of the service: decisions, and the whole loop with a database, a
//! fake nabz-bt and a fake nabd, in tokio's paused time.

use std::sync::{Arc, Mutex};

use super::*;

fn card(absence_minutes: u64) -> Settings {
    Settings {
        enabled: true,
        absence: Duration::from_secs(absence_minutes * 60),
        quiet: Quiet {
            start: 22 * 60,
            end: 8 * 60,
        },
        sleep_when_away: false,
        phones: Vec::new(),
    }
}

const NOON: LocalTime = LocalTime {
    synchronized: true,
    minute: 12 * 60,
};

#[test]
fn greeted_after_a_long_absence_outside_quiet_hours() {
    let settings = card(30);
    assert!(greets(&settings, Duration::from_secs(30 * 60), NOON));
    assert!(
        !greets(&settings, Duration::from_secs(29 * 60), NOON),
        "short absence"
    );
    let night = LocalTime {
        minute: 23 * 60,
        ..NOON
    };
    assert!(
        !greets(&settings, Duration::from_secs(3 * 3600), night),
        "quiet hours"
    );
    let morning = LocalTime {
        minute: 8 * 60,
        ..NOON
    };
    assert!(greets(&settings, Duration::from_secs(3 * 3600), morning));
}

#[test]
fn no_greeting_before_time_sync() {
    let settings = card(30);
    let unsynchronized = LocalTime {
        synchronized: false,
        ..NOON
    };
    assert!(!greets(
        &settings,
        Duration::from_secs(3 * 3600),
        unsynchronized
    ));
    assert!(unsynchronized.quiet(settings.quiet));
    // Not even with no quiet hours at all.
    let none = Quiet { start: 0, end: 0 };
    assert!(unsynchronized.quiet(none));
    assert!(!NOON.quiet(none));
}

#[test]
fn problems_of_bluetooth() {
    assert_eq!(
        bluetooth_wide(Failure::NoController),
        Some(Problem::NoController)
    );
    assert_eq!(
        bluetooth_wide(Failure::Controller),
        Some(Problem::Controller)
    );
    assert_eq!(bluetooth_wide(Failure::Remote), None);
    assert_eq!(bluetooth_wide(Failure::Timeout), None);
}

/// The tables of the card, read and written as the service does.
#[tokio::test]
#[ignore = "needs PostgreSQL: nabweb-rs/test-web.sh"]
async fn presence_in_postgres() -> Result<()> {
    let db = crate::testdb::scratch_database("nabz_presence").await?;
    let off = settings(&db).await?;
    assert!(!off.enabled && off.phones.is_empty());
    assert_eq!(off.absence, Duration::from_secs(30 * 60));
    assert_eq!(
        off.quiet,
        Quiet {
            start: 1320,
            end: 480
        }
    );
    db.batch_execute(
        "UPDATE nabpresenced_config SET enabled = true, absence_minutes = 45; \
         INSERT INTO nabpresenced_phone (name, address, greeting) VALUES \
         ('Alice', 'AA:BB:CC:DD:EE:01', 'taichi'), ('Bruno', 'AA:BB:CC:DD:EE:02', 'chor:../x')",
    )
    .await?;
    let on = settings(&db).await?;
    assert_eq!(on.absence, Duration::from_secs(45 * 60));
    let greetings: Vec<Greeting> = on.phones.iter().map(|p| p.greeting.clone()).collect();
    assert_eq!(greetings, [Greeting::Taichi, Greeting::EarsAndLights]);
    let alice = on.phones.first().map(|p| p.id).unwrap_or_default();
    set_state(&db, alice, State::Present).await?;
    set_state(&db, alice, State::Absent).await?;
    let row = db
        .query_one(
            "SELECT state, last_seen IS NOT NULL, state_at IS NOT NULL FROM nabpresenced_phone \
             WHERE id = $1",
            &[&alice],
        )
        .await?;
    assert_eq!(
        (
            row.try_get::<_, String>(0)?,
            row.try_get::<_, bool>(1)?,
            row.try_get::<_, bool>(2)?
        ),
        ("absent".to_owned(), true, true)
    );
    reset_states(&db, &[alice]).await?;
    set_problem(&db, Problem::NoController).await?;
    let row = db
        .query_one(
            "SELECT (SELECT state FROM nabpresenced_phone WHERE id = $1), problem \
             FROM nabpresenced_config",
            &[&alice],
        )
        .await?;
    assert_eq!(row.try_get::<_, String>(0)?, "unknown");
    assert_eq!(row.try_get::<_, String>(1)?, "no-controller");
    // A wrong address in the table (impossible through the card): left out.
    db.batch_execute(
        "ALTER TABLE nabpresenced_phone DROP CONSTRAINT nabpresenced_phone_address_check; \
         INSERT INTO nabpresenced_phone (name, address) VALUES ('Chloé', 'zz')",
    )
    .await?;
    assert_eq!(settings(&db).await?.phones.len(), 2);
    Ok(())
}

/// Nothing older than 24 hours stays: a state not confirmed, a last answer.
#[tokio::test]
#[ignore = "needs PostgreSQL: nabweb-rs/test-web.sh"]
async fn purge_after_24_hours_postgres() -> Result<()> {
    let db = crate::testdb::scratch_database("nabz_presence_purge").await?;
    db.batch_execute(
        "INSERT INTO nabpresenced_phone (name, address, state, state_at, last_seen) VALUES \
         ('Alice', 'AA:BB:CC:DD:EE:01', 'present', now() - interval '1 hour', now() - interval '1 hour'), \
         ('Bruno', 'AA:BB:CC:DD:EE:02', 'absent', now() - interval '25 hours', now() - interval '3 days'), \
         ('Chloé', 'AA:BB:CC:DD:EE:03', 'absent', now() - interval '1 hour', now() - interval '30 hours'), \
         ('David', 'AA:BB:CC:DD:EE:04', 'present', NULL, NULL)",
    )
    .await?;
    db.execute(PURGE, &[]).await?;
    let rows = db
        .query(
            "SELECT name, state, state_at IS NOT NULL, last_seen IS NOT NULL \
             FROM nabpresenced_phone ORDER BY name",
            &[],
        )
        .await?;
    let found: Vec<(String, String, bool, bool)> = rows
        .iter()
        .map(|row| {
            Ok((
                row.try_get(0)?,
                row.try_get(1)?,
                row.try_get(2)?,
                row.try_get(3)?,
            ))
        })
        .collect::<Result<_, tokio_postgres::Error>>()?;
    let row = |name: &str, state: &str, at: bool, seen: bool| {
        (name.to_owned(), state.to_owned(), at, seen)
    };
    assert_eq!(
        found,
        [
            row("Alice", "present", true, true),
            row("Bruno", "unknown", false, false),
            row("Chloé", "absent", true, false),
            row("David", "unknown", false, false),
        ]
    );
    db.execute(FORGET, &[]).await?;
    let left: i64 = db
        .query_one(
            "SELECT count(*) FROM nabpresenced_phone WHERE state <> 'unknown' \
             OR state_at IS NOT NULL OR last_seen IS NOT NULL",
            &[],
        )
        .await?
        .try_get(0)?;
    assert_eq!(left, 0);
    Ok(())
}

/// A fake rabbit: Alice's phone answers according to the time (present,
/// then away, then back), nabd's packets are kept. It also looks at the
/// database at [`CHECKS`] (from within a question: no timer of the test may
/// be pending while the service waits for PostgreSQL, tokio's paused time
/// would jump to it).
struct FakeRabbit {
    start: Instant,
    library: Library,
    sent: Mutex<Vec<Value>>,
    db: Arc<Client>,
    /// (state of Alice, override of the Clock) at each check.
    seen: Mutex<Vec<(String, Option<bool>)>>,
    done: tokio::sync::Notify,
}

/// Alice leaves after 3 minutes, comes back after 15.
const LEAVES: Duration = Duration::from_secs(180);
const RETURNS: Duration = Duration::from_secs(900);
/// At home, away (asleep), back.
const CHECKS: [Duration; 3] = [
    Duration::from_secs(150),
    Duration::from_secs(720),
    Duration::from_secs(1200),
];

impl FakeRabbit {
    async fn look(&self, elapsed: Duration) -> Result<()> {
        let taken = self
            .seen
            .lock()
            .map(|seen| seen.len())
            .unwrap_or(CHECKS.len());
        if CHECKS.get(taken).is_none_or(|check| elapsed < *check) {
            return Ok(());
        }
        let row = self
            .db
            .query_one(
                "SELECT (SELECT state FROM nabpresenced_phone), sleep_wakeup_override \
                 FROM nabclockd_config",
                &[],
            )
            .await?;
        let seen = (row.try_get(0)?, row.try_get(1)?);
        if let Ok(mut all) = self.seen.lock() {
            all.push(seen);
            if all.len() == CHECKS.len() {
                self.done.notify_one();
            }
        }
        Ok(())
    }
}

impl Rabbit for FakeRabbit {
    async fn send(&self, packet: &Value) -> Result<()> {
        if let Ok(mut sent) = self.sent.lock() {
            sent.push(packet.clone());
        }
        Ok(())
    }

    fn local_time(&self) -> LocalTime {
        NOON
    }

    fn library(&self) -> &Library {
        &self.library
    }

    async fn ask(&self, _address: Address) -> Result<Outcome, Problem> {
        let elapsed = Instant::now().saturating_duration_since(self.start);
        self.look(elapsed).await.map_err(|_| Problem::NoAnswer)?;
        Ok(if (LEAVES..RETURNS).contains(&elapsed) {
            Outcome::Absent
        } else {
            Outcome::Present
        })
    }
}

/// A writer of the logs, kept for the test.
#[derive(Clone, Default)]
struct Logs(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for Logs {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if let Ok(mut logs) = self.0.lock() {
            logs.extend_from_slice(bytes);
        }
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The whole loop, in paused time: Alice at home, then away (the rabbit is
/// put to sleep once she is gone, over a Clock that wants it awake), then
/// back after 12 minutes: one greeting, the override emptied (the Clock
/// decides). Nothing of her nor of her comings and goings in the logs, even
/// at debug level.
#[tokio::test(start_paused = true)]
#[ignore = "needs PostgreSQL: nabweb-rs/test-web.sh"]
async fn run_loop_postgres() -> Result<()> {
    let logs = Logs::default();
    let writer = logs.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::DEBUG)
        .with_writer(move || writer.clone())
        .finish();
    let _logging = tracing::subscriber::set_default(subscriber);
    let db = crate::testdb::scratch_database("nabz_presence_loop").await?;
    // The Clock always awake (wake up and go to sleep at 00:00): whatever the
    // time of the test, its schedule says "awake".
    db.batch_execute(&format!(
        "DELETE FROM nabclockd_config; \
         INSERT INTO nabclockd_config (id, wakeup_hour, wakeup_min, sleep_hour, sleep_min, \
         chime_hour, play_wakeup_sleep_sounds, settings_per_day{}) VALUES (1, 0, 0, 0, 0, \
         false, false, false{}); \
         UPDATE nabpresenced_config SET enabled = true, absence_minutes = 5, \
         sleep_when_away = true, quiet_start = 0, quiet_end = 0; \
         INSERT INTO nabpresenced_phone (name, address, greeting) \
         VALUES ('Alice', 'AA:BB:CC:DD:EE:01', 'ears-and-lights')",
        per_day_columns(),
        ", 0".repeat(28)
    ))
    .await?;
    let db = Arc::new(db);
    let start = Instant::now();
    let rabbit = FakeRabbit {
        start,
        library: Library::at(std::path::Path::new("/nonexistent")),
        sent: Mutex::new(Vec::new()),
        db: Arc::clone(&db),
        seen: Mutex::new(Vec::new()),
        done: tokio::sync::Notify::new(),
    };
    let (_reload_sender, reload) = watch::channel(());
    tokio::select! {
        result = run_with(&db, &rabbit, reload, fastrand::Rng::with_seed(3)) => {
            anyhow::bail!("the service stopped: {result:?}")
        }
        () = rabbit.done.notified() => {}
    }
    let seen = rabbit
        .seen
        .lock()
        .map(|seen| seen.clone())
        .unwrap_or_default();
    assert_eq!(
        seen,
        [
            ("present".to_owned(), None),
            // Asleep while away.
            ("absent".to_owned(), Some(true)),
            // At the return, the override goes: the Clock (awake) decides.
            ("present".to_owned(), None),
        ]
    );
    let sent = rabbit
        .sent
        .lock()
        .map(|sent| sent.clone())
        .unwrap_or_default();
    assert_eq!(sent.len(), 1, "one greeting: {sent:?}");
    assert_eq!(sent[0]["request_id"], greeting::REQUEST_ID);
    let logs = String::from_utf8(logs.0.lock().map(|l| l.clone()).unwrap_or_default())?;
    // Nothing of the comings and goings either, even at debug level.
    for personal in [
        "Alice", "AA:BB", "EE:01", "phone=", "id=", "greeting", "sleep",
    ] {
        assert!(!logs.contains(personal), "{personal} in the logs: {logs}");
    }
    Ok(())
}

/// The columns of the times per day of nabclockd_config.
fn per_day_columns() -> String {
    let days = [
        "monday",
        "tuesday",
        "wednesday",
        "thursday",
        "friday",
        "saturday",
        "sunday",
    ];
    days.iter()
        .flat_map(|day| {
            ["wakeup_hour", "wakeup_min", "sleep_hour", "sleep_min"]
                .map(|column| format!(", {column}_{day}"))
        })
        .collect()
}
