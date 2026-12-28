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

    fn voices(&self) -> &std::path::Path {
        std::path::Path::new("/nonexistent")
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
/// sent to sleep once she is gone, over a Clock that wants it awake), then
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
    let happenings = Happenings::default();
    tokio::select! {
        result = run_with(&db, &rabbit, reload, fastrand::Rng::with_seed(3), &happenings) => {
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

/// A fake rabbit for the phrases: every phone answers according to the
/// time (at home, away from [`LEAVES`] to [`RETURNS`], back), the packets
/// sent to nabd are kept until [`HOUSEHOLD`] greetings.
struct Returning {
    start: Instant,
    library: Library,
    voices: tempfile::TempDir,
    sent: Mutex<Vec<Value>>,
    done: tokio::sync::Notify,
}

/// The phones of [`two_phones_back`]: (first name, address, its own phrases).
const HOUSEHOLD: [(&str, &str, &[&str]); 3] = [
    (
        "Alice",
        "AA:BB:CC:DD:EE:01",
        &["Salut {prénom}, c'est toi ?"],
    ),
    ("Bruno", "AA:BB:CC:DD:EE:02", &[]),
    ("Chloé", "AA:BB:CC:DD:EE:03", &[]),
];
/// The voices ready before the returns: Alice's own phrase, and one of the
/// three phrases for everyone (migration 0009) for Bruno; none for Chloé.
const READY: [&str; 2] = ["Salut Alice, c'est toi ?", "Te revoilà, Bruno !"];

impl Rabbit for Returning {
    async fn send(&self, packet: &Value) -> Result<()> {
        if let Ok(mut sent) = self.sent.lock() {
            sent.push(packet.clone());
            if sent.len() == HOUSEHOLD.len() {
                self.done.notify_one();
            }
        }
        Ok(())
    }

    fn local_time(&self) -> LocalTime {
        NOON
    }

    fn library(&self) -> &Library {
        &self.library
    }

    fn voices(&self) -> &std::path::Path {
        self.voices.path()
    }

    async fn ask(&self, _address: Address) -> Result<Outcome, Problem> {
        let elapsed = Instant::now().saturating_duration_since(self.start);
        Ok(if (LEAVES..RETURNS).contains(&elapsed) {
            Outcome::Absent
        } else {
            Outcome::Present
        })
    }
}

/// What [`two_phones_back`] saw.
struct Returns {
    /// The greetings, in the order of the returns.
    sent: Vec<Value>,
    /// The returns told to the automations.
    welcomed: usize,
    logs: String,
    /// The files of the folder of the voices, before and after.
    files_before: Vec<String>,
    files_after: Vec<String>,
}

fn files(folder: &std::path::Path) -> Result<Vec<String>> {
    let mut names = std::fs::read_dir(folder)?
        .map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()))
        .collect::<Result<Vec<String>>>()?;
    names.sort();
    Ok(names)
}

/// Alice, Bruno and Chloé leave and come back together (in paused time),
/// each with the box "say a phrase": Alice has a phrase of her own, and
/// each the three for everyone; the voices of [`READY`] only are there. The
/// logs are kept, at debug level.
async fn two_phones_back(database: &str) -> Result<Returns> {
    let logs = Logs::default();
    let writer = logs.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::DEBUG)
        .with_writer(move || writer.clone())
        .finish();
    let _logging = tracing::subscriber::set_default(subscriber);
    let db = crate::testdb::scratch_database(database).await?;
    db.batch_execute(
        "UPDATE nabpresenced_config SET enabled = true, absence_minutes = 5, \
         quiet_start = 0, quiet_end = 0",
    )
    .await?;
    for (name, address, own) in HOUSEHOLD {
        let id: i32 = db
            .query_one(
                "INSERT INTO nabpresenced_phone (name, address, speak_phrase) \
                 VALUES ($1, $2, true) RETURNING id",
                &[&name, &address],
            )
            .await?
            .try_get(0)?;
        for phrase in own {
            db.execute(
                "INSERT INTO nabpresenced_phrase (phone_id, text) VALUES ($1, $2)",
                &[&id, phrase],
            )
            .await?;
        }
    }
    let rabbit = Returning {
        start: Instant::now(),
        library: Library::at(std::path::Path::new("/nonexistent")),
        voices: tempfile::tempdir()?,
        sent: Mutex::new(Vec::new()),
        done: tokio::sync::Notify::new(),
    };
    for text in READY {
        std::fs::write(nabvoices::path(rabbit.voices(), text, Tone::Normal), b"mp3")?;
    }
    let files_before = files(rabbit.voices())?;
    let (_reload_sender, reload) = watch::channel(());
    let happenings = Happenings::default();
    let mut heard = happenings.subscribe();
    tokio::select! {
        result = run_with(&db, &rabbit, reload, fastrand::Rng::with_seed(5), &happenings) => {
            anyhow::bail!("the service stopped: {result:?}")
        }
        () = rabbit.done.notified() => {}
    }
    let sent = rabbit
        .sent
        .lock()
        .map(|sent| sent.clone())
        .unwrap_or_default();
    let logs = String::from_utf8(logs.0.lock().map(|l| l.clone()).unwrap_or_default())?;
    let mut welcomed = 0;
    while let Ok(happening) = heard.try_recv() {
        assert_eq!(happening, Happening::WelcomeHome);
        welcomed += 1;
    }
    Ok(Returns {
        sent,
        welcomed,
        logs,
        files_before,
        files_after: files(rabbit.voices())?,
    })
}

/// The phrase of a greeting: the audio of its second item, if any.
fn phrase_of(packet: &Value) -> Option<&str> {
    packet["sequence"].get(1)?["audio"][0].as_str()
}

/// Three phones back at once: three greetings, one by question (never two
/// in one packet), each with its own phrase or none.
#[tokio::test(start_paused = true)]
#[ignore = "needs PostgreSQL: nabweb-rs/test-web.sh"]
async fn two_phones_back_each_their_phrase_postgres() -> Result<()> {
    let returns = two_phones_back("nabz_presence_phrases").await?;
    let mut phrases: Vec<Option<&str>> = returns.sent.iter().map(phrase_of).collect();
    phrases.sort_unstable();
    let alice = nabvoices::resource(READY[0], Tone::Normal);
    let bruno = nabvoices::resource(READY[1], Tone::Normal);
    let mut expected = vec![None, Some(alice.as_str()), Some(bruno.as_str())];
    expected.sort_unstable();
    assert_eq!(phrases, expected, "{:?}", returns.sent);
    for packet in &returns.sent {
        assert_eq!(packet["request_id"], greeting::REQUEST_ID);
        assert!(packet["sequence"][0].get("choreography").is_some());
    }
    Ok(())
}

/// A return asks nothing of the message server: the service only looks
/// at the folder of the voices, never writes to it (a voice not ready is
/// not asked for: Chloé's), and its code does not reach the server.
#[tokio::test(start_paused = true)]
#[ignore = "needs PostgreSQL: nabweb-rs/test-web.sh"]
async fn arrival_asks_nothing_of_the_voice_server_postgres() -> Result<()> {
    let returns = two_phones_back("nabz_presence_no_server").await?;
    assert_eq!(returns.sent.len(), HOUSEHOLD.len());
    // Each return told to the automations too, nothing more.
    assert_eq!(returns.welcomed, HOUSEHOLD.len());
    assert_eq!(returns.files_after, returns.files_before);
    for (name, code) in [
        ("mod.rs", include_str!("mod.rs")),
        ("greeting.rs", include_str!("greeting.rs")),
        ("phrases.rs", include_str!("phrases.rs")),
        ("household.rs", include_str!("household.rs")),
        ("sleep.rs", include_str!("sleep.rs")),
    ] {
        for server in ["crate::voice", "voice::", "messages::"] {
            let uses = code
                .lines()
                .filter(|line| !line.trim_start().starts_with("//"))
                .any(|line| line.contains(server));
            assert!(!uses, "{name} uses {server}");
        }
    }
    Ok(())
}

/// Nothing of the returns in the logs, even at debug level: no first name,
/// no phrase, no voice.
#[tokio::test(start_paused = true)]
#[ignore = "needs PostgreSQL: nabweb-rs/test-web.sh"]
async fn welcome_logs_nothing_postgres() -> Result<()> {
    let returns = two_phones_back("nabz_presence_quiet_logs").await?;
    assert_eq!(returns.sent.len(), HOUSEHOLD.len());
    let mut personal: Vec<String> = [
        "Alice", "Bruno", "Chlo", "AA:BB", "phrase", "voices", "greeting",
    ]
    .map(str::to_owned)
    .to_vec();
    personal.extend(READY.iter().map(|text| nabvoices::key(text, Tone::Normal)));
    personal.extend(["Salut", "revoilà", "Bonjour", "Contente"].map(str::to_owned));
    for word in personal {
        assert!(
            !returns.logs.contains(&word),
            "{word} in the logs: {}",
            returns.logs
        );
    }
    Ok(())
}
