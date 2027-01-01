//! Tests of the voices prepared: the decisions of [`Preparer`] (pure, the
//! time given), the cleaning, a round against a fake message server, and
//! the voices wanted from the database (`_postgres`: nabweb-rs/test-web.sh).

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::*;

const SERVER: &str = "https://voix.example.org";
const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(3600);

fn voice(text: &str) -> Voice {
    voice_in(text, Tone::Normal)
}

fn voice_in(text: &str, tone: Tone) -> Voice {
    Voice::new(text.to_owned(), tone, Timestamp::UNIX_EPOCH, false)
}

fn none_ready(_: &Voice) -> bool {
    false
}

/// Enrolled on [`SERVER`], without a voice of its own.
fn server() -> Makers<'static> {
    Makers {
        server: Some(SERVER),
        local: LocalState::Missing,
    }
}

/// Neither a server nor a voice of its own.
fn nobody() -> Makers<'static> {
    Makers {
        server: None,
        ..server()
    }
}

/// `now`, in the day (the voices not urgent wait), long before every due.
fn at(now: Instant) -> Moment {
    Moment {
        now,
        wall: Timestamp::UNIX_EPOCH,
        night: false,
    }
}

fn refused(status: u16) -> VoiceError {
    VoiceError::Refused {
        status,
        detail: String::new(),
    }
}

/// The names of the files in `folder`, sorted.
fn files(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .map(|entries| {
            entries
                .flatten()
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

fn touch(path: &Path) {
    std::fs::write(path, b"mp3").unwrap_or_default();
}

/// While a request is being made, nothing else is asked: the server makes
/// one voice of this rabbit at a time; the next one once it is ready.
#[test]
fn one_request_at_a_time() {
    let voices = [voice("Bonjour Léa !"), voice("Bonjour Tom !")];
    let mut preparer = Preparer::default();
    let now = Instant::now();
    assert_eq!(
        preparer.next(&voices, none_ready, server(), at(now)),
        Step::Ask(0)
    );
    preparer.asked(voices[0].key().to_owned(), 7, SERVER, now);
    let follow = Step::Follow {
        id: 7,
        file: format!("{}.mp3", voices[0].key()),
    };
    for later in [now, now + MINUTE, now + 2 * HOUR] {
        assert_eq!(
            preparer.next(&voices, none_ready, server(), at(later)),
            follow
        );
    }
    // Still being made after the wait: followed again.
    preparer.followed(&Ok(Synthesized::TooLong), now + HOUR);
    assert_eq!(
        preparer.next(&voices, none_ready, server(), at(now + HOUR)),
        follow
    );
    preparer.followed(&Ok(Synthesized::Ready), now + HOUR);
    let first_ready = |voice: &Voice| voice.text == "Bonjour Léa !";
    assert_eq!(
        preparer.next(&voices, first_ready, server(), at(now + HOUR)),
        Step::Ask(1)
    );
}

/// The server refuses the requests (429): waits of 10, 20, 40, then 60
/// minutes, nothing asked meanwhile; back to 10 after a request accepted.
#[test]
fn burst_of_429_backs_off() {
    let voices = [voice("Coucou")];
    let mut preparer = Preparer::default();
    let mut now = Instant::now();
    for minutes in [10, 20, 40, 60, 60] {
        assert_eq!(
            preparer.next(&voices, none_ready, server(), at(now)),
            Step::Ask(0)
        );
        preparer.ask_failed(voices[0].key().to_owned(), &refused(429), now);
        let wait = minutes * MINUTE;
        assert_eq!(
            preparer.next(&voices, none_ready, server(), at(now)),
            Step::Wait(wait)
        );
        assert_eq!(
            preparer.next(&voices, none_ready, server(), at(now + wait - MINUTE)),
            Step::Wait(MINUTE)
        );
        now += wait;
    }
    assert_eq!(
        preparer.next(&voices, none_ready, server(), at(now)),
        Step::Ask(0)
    );
    preparer.asked(voices[0].key().to_owned(), 1, SERVER, now);
    // Refused while followed: the same waits, from the first again.
    preparer.followed(&Err(refused(429)), now);
    assert_eq!(
        preparer.next(&voices, none_ready, server(), at(now)),
        Step::Wait(10 * MINUTE)
    );
    // The request is kept: followed after the wait, not asked again.
    assert_eq!(
        preparer.next(&voices, none_ready, server(), at(now + 10 * MINUTE)),
        Step::Follow {
            id: 1,
            file: format!("{}.mp3", voices[0].key())
        }
    );
}

/// At most 10 requests in an hour and 30 in a day: half of the limits of
/// the server (20 and 60), the other half for the texts said at once.
#[test]
fn preparation_keeps_half_of_the_server_limits() {
    let voices = [voice("Phrase")];
    let mut preparer = Preparer::default();
    let start = Instant::now();
    let mut asked = 0;
    // Every two hours, 10 requests in 10 seconds.
    for hour in 0..3 {
        let top = start + hour * 2 * HOUR;
        for second in 0..10 {
            let now = top + Duration::from_secs(second);
            assert_eq!(
                preparer.next(&voices, none_ready, server(), at(now)),
                Step::Ask(0),
                "hour {hour}, request {second}"
            );
            preparer.asked(voices[0].key().to_owned(), asked, SERVER, now);
            preparer.followed(&Ok(Synthesized::Ready), now);
            asked += 1;
        }
        let now = top + Duration::from_secs(10);
        let expected = if hour < 2 {
            // The first of the hour leaves it an hour after it.
            HOUR - Duration::from_secs(10)
        } else {
            // 30 today: the first of the day leaves it a day after it.
            24 * HOUR - 4 * HOUR - Duration::from_secs(10)
        };
        assert_eq!(
            preparer.next(&voices, none_ready, server(), at(now)),
            Step::Wait(expected),
            "hour {hour}"
        );
    }
    assert_eq!(asked, 30);
    assert_eq!(
        preparer.next(&voices, none_ready, server(), at(start + 24 * HOUR)),
        Step::Ask(0)
    );
}

/// The voice being made is no longer wanted (the message cancelled, the
/// phrase changed, its phone removed): not followed, the next one asked.
#[test]
fn request_no_longer_wanted_is_dropped() {
    let mut preparer = Preparer::default();
    let now = Instant::now();
    preparer.asked(voice("A").key().to_owned(), 7, SERVER, now);
    let voices = [voice("B")];
    assert_eq!(
        preparer.next(&voices, none_ready, server(), at(now)),
        Step::Ask(0)
    );
}

/// Texts the server refuses one after the other (422) still count in
/// the rate: no burst of requests.
#[test]
fn refused_texts_still_count_in_the_rate() {
    let voices: Vec<Voice> = (0..40).map(|n| voice(&format!("Texte {n}"))).collect();
    let mut preparer = Preparer::default();
    let now = Instant::now();
    let mut asked = 0;
    while let Step::Ask(index) = preparer.next(&voices, none_ready, server(), at(now)) {
        preparer.ask_failed(voices[index].key().to_owned(), &refused(422), now);
        asked += 1;
    }
    assert_eq!(asked, 10);
}

/// A refusal of the server for the text itself (422): that voice is tried
/// again a day later, the others go on.
#[test]
fn refused_text_tried_again_a_day_later() {
    let voices = [voice("Trop long"), voice("Court")];
    let mut preparer = Preparer::default();
    let now = Instant::now();
    preparer.ask_failed(voices[0].key().to_owned(), &refused(422), now);
    assert_eq!(
        preparer.next(&voices, none_ready, server(), at(now)),
        Step::Ask(1)
    );
    let second_ready = |voice: &Voice| voice.text == "Court";
    assert_eq!(
        preparer.next(&voices, second_ready, server(), at(now + HOUR)),
        Step::Wait(23 * HOUR)
    );
    assert_eq!(
        preparer.next(&voices, second_ready, server(), at(now + 24 * HOUR)),
        Step::Ask(0)
    );
    // A synthesis that failed: the same.
    preparer.asked(voices[0].key().to_owned(), 3, SERVER, now + 24 * HOUR);
    preparer.followed(
        &Ok(Synthesized::Failed("synthesis failed".to_owned())),
        now + 24 * HOUR,
    );
    assert_eq!(
        preparer.next(&voices, second_ready, server(), at(now + 25 * HOUR)),
        Step::Wait(23 * HOUR)
    );
}

/// Nothing missing, or every missing voice said already: idle until the
/// settings change.
#[test]
fn nothing_to_prepare() {
    let mut said = voice("Dit ce matin");
    said.said = true;
    let mut preparer = Preparer::default();
    let now = Instant::now();
    assert_eq!(
        preparer.next(&[], none_ready, server(), at(now)),
        Step::Idle
    );
    assert_eq!(
        preparer.next(&[said], none_ready, server(), at(now)),
        Step::Idle
    );
    assert_eq!(
        preparer.next(&[voice("Prêt")], |_| true, server(), at(now)),
        Step::Idle
    );
}

/// The rabbit enrolled on another server: the request being made is
/// forgotten (unknown there), its voice asked of the new one.
#[test]
fn new_server_forgets_the_request() {
    let voices = [voice("Coucou")];
    let mut preparer = Preparer::default();
    let now = Instant::now();
    preparer.asked(voices[0].key().to_owned(), 7, SERVER, now);
    assert_eq!(
        preparer.next(
            &voices,
            none_ready,
            Makers {
                server: Some("https://autre.example.org"),
                ..server()
            },
            at(now)
        ),
        Step::Ask(0)
    );
}

/// The token revoked (401) or the server unreachable: 10 minutes, then
/// followed again; forgotten by the server (404): asked again at once.
#[test]
fn revoked_or_unreachable_server_backs_off() {
    let voices = [voice("Coucou")];
    let follow = Step::Follow {
        id: 7,
        file: format!("{}.mp3", voices[0].key()),
    };
    let now = Instant::now();
    for error in [
        refused(401),
        VoiceError::Unreachable("timeout"),
        refused(500),
    ] {
        let mut preparer = Preparer::default();
        preparer.asked(voices[0].key().to_owned(), 7, SERVER, now);
        preparer.followed(&Err(error), now);
        assert_eq!(
            preparer.next(&voices, none_ready, server(), at(now)),
            Step::Wait(10 * MINUTE)
        );
        assert_eq!(
            preparer.next(&voices, none_ready, server(), at(now + 10 * MINUTE)),
            follow
        );
    }
    let mut preparer = Preparer::default();
    preparer.asked(voices[0].key().to_owned(), 7, SERVER, now);
    preparer.followed(&Err(refused(404)), now);
    assert_eq!(
        preparer.next(&voices, none_ready, server(), at(now)),
        Step::Ask(0)
    );
    // A server without announcements (404 to the request): 10 minutes, not
    // a request in a loop.
    preparer.ask_failed(voices[0].key().to_owned(), &refused(404), now);
    assert_eq!(
        preparer.next(&voices, none_ready, server(), at(now)),
        Step::Wait(10 * MINUTE)
    );
}

/// Not enrolled any more: nothing asked (the rabbit downloads its Piper
/// model to prepare its voices itself), the request forgotten, and the
/// voices made are kept (the cleaning looks at the voices wanted only).
#[test]
fn files_kept_without_server() {
    let folder = tempfile::tempdir().unwrap_or_else(|_| std::process::abort());
    let voices = [voice("Joyeux anniversaire Léa !")];
    touch(&voices[0].path(folder.path()));
    let mut preparer = Preparer::default();
    let now = Instant::now();
    preparer.asked(voice("Autre").key().to_owned(), 7, SERVER, now);
    assert_eq!(
        preparer.next(&voices, none_ready, nobody(), at(now)),
        Step::Fetch
    );
    remove_unused(folder.path(), &voices, SystemTime::now());
    assert_eq!(files(folder.path()), [format!("{}.mp3", voices[0].key())]);
    // Enrolled again on the same server: the request was forgotten.
    assert_eq!(
        preparer.next(&voices, none_ready, server(), at(now)),
        Step::Ask(0)
    );
}

/// A text changed after its voice was made: a new name, asked; the old
/// voice removed by the cleaning.
#[test]
fn changed_text_gets_a_new_voice_old_one_removed() {
    let folder = tempfile::tempdir().unwrap_or_else(|_| std::process::abort());
    let old = voice("Joyeux anniversaire Léa !");
    touch(&old.path(folder.path()));
    let new = [voice("Bon anniversaire Léa !")];
    assert_ne!(old.key(), new[0].key());
    remove_unused(folder.path(), &new, SystemTime::now());
    assert!(files(folder.path()).is_empty());
    let mut preparer = Preparer::default();
    let ready = |voice: &Voice| voice.path(folder.path()).exists();
    assert_eq!(
        preparer.next(&new, ready, server(), at(Instant::now())),
        Step::Ask(0)
    );
    // The tone is part of the voice: the same text calmer is another one.
    let calm = voice_in("Bon anniversaire Léa !", Tone::Calme);
    assert_ne!(calm.key(), new[0].key());
}

/// An unfinished download (nabz stopped while writing it) is removed by
/// the first cleaning; what is not a voice is left.
#[test]
fn orphan_part_removed_at_start() {
    let folder = tempfile::tempdir().unwrap_or_else(|_| std::process::abort());
    let kept = voice("Bonjour Léa !");
    touch(&kept.path(folder.path()));
    touch(&kept.path(folder.path()).with_extension("part"));
    touch(&folder.path().join("0123456789abcdef.part"));
    touch(&folder.path().join("LISEZMOI.txt"));
    remove_unused(
        folder.path(),
        std::slice::from_ref(&kept),
        SystemTime::now(),
    );
    assert_eq!(
        files(folder.path()),
        [format!("{}.mp3", kept.key()), "LISEZMOI.txt".to_owned()]
    );
    // No folder yet: nothing to do, no error.
    remove_unused(&folder.path().join("absent"), &[kept], SystemTime::now());
}

/// nabz restarted while the server made a voice: the request is not
/// known any more, so it is asked again, once, and then followed.
#[test]
fn request_lost_at_restart_is_asked_once_again() {
    let folder = tempfile::tempdir().unwrap_or_else(|_| std::process::abort());
    let voices = [voice("Bonjour Léa !")];
    let now = Instant::now();
    let mut before = Preparer::default();
    before.asked(voices[0].key().to_owned(), 7, SERVER, now);
    // Stopped while downloading.
    touch(&voices[0].path(folder.path()).with_extension("part"));
    drop(before);
    let mut after = Preparer::default();
    remove_unused(folder.path(), &voices, SystemTime::now());
    assert!(files(folder.path()).is_empty());
    let ready = |voice: &Voice| voice.path(folder.path()).exists();
    assert_eq!(after.next(&voices, ready, server(), at(now)), Step::Ask(0));
    after.asked(voices[0].key().to_owned(), 8, SERVER, now);
    for later in [now, now + MINUTE, now + HOUR] {
        assert!(matches!(
            after.next(&voices, ready, server(), at(later)),
            Step::Follow { id: 8, .. }
        ));
    }
}

/// The voices are made the soonest needed first, each (text, tone) once:
/// a phrase said to two phones, a wish that is also a scheduled message.
#[test]
fn same_voice_wanted_twice_is_made_once() {
    let at = |second| Timestamp::from_second(second).unwrap_or_default();
    let voices = merge(vec![
        Voice {
            due: ANY_TIME,
            ..voice("Bonjour Léa !")
        },
        Voice {
            due: at(300),
            ..voice("Joyeux anniversaire Léa !")
        },
        Voice {
            due: at(100),
            said: true,
            ..voice("Joyeux anniversaire Léa !")
        },
        Voice {
            due: at(200),
            ..voice_in("Joyeux anniversaire Léa !", Tone::Calme)
        },
        Voice {
            due: ANY_TIME,
            ..voice("Bonjour Léa !")
        },
    ]);
    let summary: Vec<(&str, Tone, i64, bool)> = voices
        .iter()
        .map(|voice| {
            (
                voice.text.as_str(),
                voice.tone,
                voice.due.as_second(),
                voice.said,
            )
        })
        .collect();
    assert_eq!(
        summary,
        [
            // Said once, still wanted once: not said.
            ("Joyeux anniversaire Léa !", Tone::Normal, 100, false),
            ("Joyeux anniversaire Léa !", Tone::Calme, 200, false),
            ("Bonjour Léa !", Tone::Normal, ANY_TIME.as_second(), false),
        ]
    );
}

/// A fake message server: every request to `/annonces` gets the id 7, its
/// state is "pret", its audio `AUDIO`. Returns its URL, the bodies of the
/// requests (POST) and the count of requests served.
async fn voice_server() -> anyhow::Result<(String, Arc<Mutex<Vec<String>>>, Arc<AtomicUsize>)> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}", listener.local_addr()?);
    let posted = Arc::new(Mutex::new(Vec::new()));
    let served = Arc::new(AtomicUsize::new(0));
    let (posts, count) = (Arc::clone(&posted), Arc::clone(&served));
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let mut received = Vec::new();
            let mut buffer = [0; 1024];
            let (head, body) = loop {
                let text = String::from_utf8_lossy(&received).into_owned();
                if let Some((head, rest)) = text.split_once("\r\n\r\n") {
                    let length = head
                        .lines()
                        .find_map(|line| {
                            let (name, value) = line.split_once(':')?;
                            name.eq_ignore_ascii_case("content-length")
                                .then(|| value.trim().parse::<usize>().ok())?
                        })
                        .unwrap_or(0);
                    if rest.len() >= length {
                        break (head.to_owned(), rest.to_owned());
                    }
                }
                match socket.read(&mut buffer).await {
                    Ok(0) | Err(_) => break (String::new(), String::new()),
                    Ok(read) => received.extend_from_slice(&buffer[..read]),
                }
            };
            let line = head.lines().next().unwrap_or_default().to_owned();
            let answer: Vec<u8> = if line.starts_with("POST /api/v1/annonces ") {
                if let Ok(mut posts) = posts.lock() {
                    posts.push(body);
                }
                json_answer(r#"{"id": 7}"#)
            } else if line.starts_with("GET /api/v1/annonces/7/audio ") {
                let mut answer =
                    format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", AUDIO.len())
                        .into_bytes();
                answer.extend_from_slice(AUDIO);
                answer
            } else if line.starts_with("GET /api/v1/annonces/7 ") {
                json_answer(r#"{"id": 7, "statut": "pret", "ton": "normal"}"#)
            } else {
                b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_vec()
            };
            let _ = socket.write_all(&answer).await;
            let _ = socket.shutdown().await;
            count.fetch_add(1, Ordering::Relaxed);
        }
    });
    Ok((url, posted, served))
}

const AUDIO: &[u8] = b"ID3 une voix";

fn json_answer(body: &str) -> Vec<u8> {
    format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .into_bytes()
}

/// The tools of the rabbit, for [`Rabbit`].
struct Tools {
    piper: Piper,
    downloads: reqwest::Client,
}

impl Tools {
    fn new(piper: Piper) -> Tools {
        Tools {
            piper,
            downloads: reqwest::Client::new(),
        }
    }

    /// The rabbit with the Piper model `voice` in `dir`.
    fn local<'a>(&'a self, dir: &'a Path, voice: Option<PiperVoice>) -> Rabbit<'a> {
        Rabbit {
            piper: &self.piper,
            downloads: &self.downloads,
            dir,
            voice,
        }
    }
}

/// A rabbit that never computes its voices (no voice of its own).
fn server_only(tools: &Tools) -> Rabbit<'_> {
    tools.local(Path::new("/nonexistent"), None)
}

fn enrolment(url: &str) -> Enrolment {
    Enrolment {
        server_url: url.to_owned(),
        token: "jeton".to_owned(),
        rabbit_name: "Lapinou".to_owned(),
    }
}

/// A round after the other against the fake server: the voice asked in
/// its tone, followed, downloaded under its name; then nothing more.
#[tokio::test]
async fn a_voice_is_asked_then_downloaded_under_its_name() -> anyhow::Result<()> {
    let (url, posted, _) = voice_server().await?;
    let folder = tempfile::tempdir()?;
    let voices_dir = folder.path().join("voices");
    let voices = [voice_in("Bonne nuit", Tone::Calme)];
    let (http, enrolment) = (voice::http_client()?, enrolment(&url));
    let (_ring, mut rings) = watch::channel(());
    let (_reload_sender, mut reload) = watch::channel(());
    let tools = Tools::new(Piper::default());
    let local = server_only(&tools);
    let mut preparer = Preparer::default();
    let mut waits = Vec::new();
    // Asked, then followed and downloaded, then ready.
    for _ in 0..3 {
        waits.push(
            advance(
                &mut preparer,
                &voices,
                &voices_dir,
                &http,
                &enrolment,
                &local,
                LocalState::Missing,
                false,
                &mut rings,
                &mut reload,
            )
            .await?,
        );
    }
    assert_eq!(waits, [Some(Duration::ZERO), Some(Duration::ZERO), None]);
    assert_eq!(
        std::fs::read(voices[0].file(&voices_dir, Origin::Server))?,
        AUDIO
    );
    assert_eq!(files(&voices_dir), [format!("{}.mp3", voices[0].key())]);
    let posted = posted.lock().map(|posts| posts.clone()).unwrap_or_default();
    assert_eq!(posted.len(), 1, "{posted:?}");
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&posted[0])?,
        serde_json::json!({"texte": "Bonne nuit", "ton": "calme"})
    );
    Ok(())
}

/// The card cannot be written (here, the folder would be under a file):
/// no part left, 10 minutes before the download is tried again, the
/// request kept.
#[tokio::test]
async fn unwritable_folder_backs_off_without_part() -> anyhow::Result<()> {
    let (url, posted, _) = voice_server().await?;
    let folder = tempfile::tempdir()?;
    touch(&folder.path().join("fichier"));
    let voices_dir = folder.path().join("fichier").join("voices");
    let voices = [voice("Bonjour Léa !")];
    let (http, enrolment) = (voice::http_client()?, enrolment(&url));
    let (_ring, mut rings) = watch::channel(());
    let (_reload_sender, mut reload) = watch::channel(());
    let tools = Tools::new(Piper::default());
    let local = server_only(&tools);
    let mut preparer = Preparer::default();
    for _ in 0..2 {
        advance(
            &mut preparer,
            &voices,
            &voices_dir,
            &http,
            &enrolment,
            &local,
            LocalState::Missing,
            false,
            &mut rings,
            &mut reload,
        )
        .await?;
    }
    assert!(preparer.unwritable_told);
    let wait = advance(
        &mut preparer,
        &voices,
        &voices_dir,
        &http,
        &enrolment,
        &local,
        LocalState::Missing,
        false,
        &mut rings,
        &mut reload,
    )
    .await?;
    assert!(
        wait.is_some_and(|wait| wait > 9 * MINUTE && wait <= 10 * MINUTE),
        "{wait:?}"
    );
    assert_eq!(files(folder.path()), ["fichier"]);
    assert!(preparer.asked.is_some());
    assert_eq!(
        posted.lock().map(|posts| posts.len()).unwrap_or_default(),
        1
    );
    Ok(())
}

/// A change of the settings while a request is followed ends the wait at
/// once (another server, other voices): a new round, the request kept.
#[tokio::test]
async fn a_reload_ends_the_following() -> anyhow::Result<()> {
    // A server that never answers (its connections wait in the backlog).
    let silent = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}", silent.local_addr()?);
    let (http, enrolment) = (voice::http_client()?, enrolment(&url));
    let voices = [voice("Coucou")];
    let tools = Tools::new(Piper::default());
    let local = server_only(&tools);
    let mut preparer = Preparer::default();
    preparer.asked(
        voices[0].key().to_owned(),
        7,
        &enrolment.server_url,
        Instant::now(),
    );
    let (_ring, mut rings) = watch::channel(());
    let (reload_sender, mut reload) = watch::channel(());
    reload_sender.send_replace(());
    let folder = tempfile::tempdir()?;
    let wait = advance(
        &mut preparer,
        &voices,
        folder.path(),
        &http,
        &enrolment,
        &local,
        LocalState::Missing,
        false,
        &mut rings,
        &mut reload,
    )
    .await?;
    assert_eq!(wait, Some(Duration::ZERO));
    assert!(preparer.asked.is_some() && preparer.backoff_until.is_none());
    Ok(())
}

/// The voices wanted from the three tables: the wishes (default and
/// custom, the next celebration first), the scheduled messages (in their
/// tone; said ones kept, not made), the phrases of the phones that say one
/// (theirs and those for everyone, with the name).
#[tokio::test]
#[ignore = "needs PostgreSQL: nabweb-rs/test-web.sh"]
async fn voices_wanted_from_the_three_sources_postgres() -> anyhow::Result<()> {
    let db = crate::testdb::scratch_database("nabz_voix_voulues").await?;
    fill_tables(&db).await?;
    let now: Timestamp = "2026-12-12T10:00:00Z".parse()?;
    let zone = TimeZone::get("Europe/Paris")?;
    let voices = wanted(&db, now, &zone, false).await?;
    let summary: Vec<(&str, Tone, bool)> = voices
        .iter()
        .map(|voice| (voice.text.as_str(), voice.tone, voice.said))
        .collect();
    assert_eq!(
        summary,
        [
            ("Debout !", Tone::Enjoue, true),
            ("Joyeux anniversaire Léa !", Tone::Normal, false),
            ("Bonne nuit", Tone::Calme, false),
            ("Bravo Tom !", Tone::Normal, false),
            ("Bonjour Léa !", Tone::Normal, false),
            ("Te revoilà, Léa !", Tone::Normal, false),
            ("Contente de te revoir, Léa.", Tone::Normal, false),
            ("Salut ma Léa", Tone::Normal, false),
        ]
    );
    // The next celebration of Léa (December 13), at midnight in Paris.
    assert_eq!(voices[1].due, "2026-12-12T23:00:00Z".parse()?);
    Ok(())
}

/// The card Accueil off: no voice of a phrase wanted (the others stay).
#[tokio::test]
#[ignore = "needs PostgreSQL: nabweb-rs/test-web.sh"]
async fn no_phrase_voices_with_the_welcome_off_postgres() -> anyhow::Result<()> {
    let db = crate::testdb::scratch_database("nabz_voix_accueil_eteint").await?;
    fill_tables(&db).await?;
    let zone = TimeZone::get("Europe/Paris")?;
    let now: Timestamp = "2026-12-12T10:00:00Z".parse()?;
    let phrases = |voices: &[Voice]| voices.iter().filter(|voice| voice.due == ANY_TIME).count();
    let on = wanted(&db, now, &zone, false).await?;
    assert!(phrases(&on) > 0);
    db.batch_execute("UPDATE nabpresenced_config SET enabled = false")
        .await?;
    let off = wanted(&db, now, &zone, false).await?;
    assert_eq!(phrases(&off), 0);
    assert_eq!(off.len(), on.len() - phrases(&on));
    Ok(())
}

/// The same voices whatever the clock says (not set yet: 1970), but the
/// phrase of the Rabbit Day, that of the year: so the cleaning waits for
/// the clock, and the voice of the right year stays.
#[tokio::test]
#[ignore = "needs PostgreSQL: nabweb-rs/test-web.sh"]
async fn cleaning_waits_for_the_clock_postgres() -> anyhow::Result<()> {
    let db = crate::testdb::scratch_database("nabz_voix_horloge").await?;
    fill_tables(&db).await?;
    db.batch_execute("UPDATE nabbirthdayd_rabbit_day SET enabled = true")
        .await?;
    let zone = TimeZone::get("Europe/Paris")?;
    let texts = |voices: &[Voice], day: &str| {
        let mut texts: Vec<String> = voices
            .iter()
            .map(|voice| voice.text.clone())
            .filter(|text| text != day)
            .collect();
        texts.sort();
        texts
    };
    let (right_day, unset_day) = (
        nabvoices::rabbit_day_phrase(2027, true),
        nabvoices::rabbit_day_phrase(1970, true),
    );
    assert_ne!(right_day, unset_day);
    let right = wanted(&db, "2026-12-12T10:00:00Z".parse()?, &zone, false).await?;
    let unset = wanted(&db, Timestamp::UNIX_EPOCH, &zone, false).await?;
    assert!(right.iter().any(|voice| voice.text == right_day));
    assert!(unset.iter().any(|voice| voice.text == unset_day));
    assert_eq!(texts(&right, right_day), texts(&unset, unset_day));
    assert_eq!(right.len(), 9);
    let folder = tempfile::tempdir()?;
    for voice in &right {
        touch(&voice.path(folder.path()));
    }
    clean(folder.path(), &unset, false).await?;
    assert_eq!(files(folder.path()).len(), 9, "the clock not set: kept");
    clean(folder.path(), &right, true).await?;
    assert_eq!(files(folder.path()).len(), 9);
    clean(folder.path(), &unset, true).await?;
    assert_eq!(files(folder.path()).len(), 8);
    Ok(())
}

/// The five phrases of the room, in the language of the rabbit, if its
/// board has a sensor, without a row in the history (a backup restored has
/// none); none without a sensor.
#[tokio::test]
#[ignore = "needs PostgreSQL: nabweb-rs/test-web.sh"]
async fn room_phrases_with_a_sensor_postgres() -> anyhow::Result<()> {
    let db = crate::testdb::scratch_database("nabz_voix_piece").await?;
    db.batch_execute("UPDATE nabbirthdayd_rabbit_day SET enabled = false")
        .await?;
    let zone = TimeZone::get("Europe/Paris")?;
    let now: Timestamp = "2026-12-12T10:00:00Z".parse()?;
    let texts = |voices: Vec<Voice>| -> Vec<String> {
        voices.into_iter().map(|voice| voice.text).collect()
    };
    assert_eq!(
        texts(wanted(&db, now, &zone, false).await?),
        Vec::<String>::new()
    );
    assert_eq!(
        texts(wanted(&db, now, &zone, true).await?),
        nabclient::climate::phrases(true)
    );
    db.batch_execute("UPDATE nabd_config SET locale = 'en_US'")
        .await?;
    assert_eq!(
        texts(wanted(&db, now, &zone, true).await?),
        nabclient::climate::phrases(false)
    );
    Ok(())
}

/// The ten sentences of the rain within the hour, in the language of the
/// rabbit, once the Weather row says it aloud (1.24); none before.
#[tokio::test]
#[ignore = "needs PostgreSQL: nabweb-rs/test-web.sh"]
async fn rain_phrases_said_aloud_postgres() -> anyhow::Result<()> {
    let db = crate::testdb::scratch_database("nabz_voix_pluie").await?;
    db.batch_execute("UPDATE nabbirthdayd_rabbit_day SET enabled = false")
        .await?;
    let zone = TimeZone::get("Europe/Paris")?;
    let now: Timestamp = "2026-12-12T10:00:00Z".parse()?;
    let texts = |voices: Vec<Voice>| -> Vec<String> {
        voices.into_iter().map(|voice| voice.text).collect()
    };
    assert_eq!(
        texts(wanted(&db, now, &zone, false).await?),
        Vec::<String>::new()
    );
    db.batch_execute("UPDATE nabweatherd_config SET rain_aloud = true")
        .await?;
    assert_eq!(
        texts(wanted(&db, now, &zone, false).await?),
        meteofrance::rain::phrases(meteofrance::rain::Language::French)
    );
    db.batch_execute("UPDATE nabd_config SET locale = 'en_US'")
        .await?;
    assert_eq!(
        texts(wanted(&db, now, &zone, false).await?),
        meteofrance::rain::phrases(meteofrance::rain::Language::English)
    );
    Ok(())
}

/// The exquisite corpses drawn in advance (1.25): wanted at any time, a
/// sentence done kept but never asked; without a server, the rabbit
/// computes them at night only, not by day.
#[tokio::test]
#[ignore = "needs PostgreSQL: nabweb-rs/test-web.sh"]
async fn exquisite_corpses_at_night_postgres() -> anyhow::Result<()> {
    let db = crate::testdb::scratch_database("nabz_voix_cadavres").await?;
    db.batch_execute(
        "UPDATE nabbirthdayd_rabbit_day SET enabled = false; \
         INSERT INTO nabcadavred_phrase (text, language, style) \
         VALUES ('Vends théière polie.', 'fr', 'ad'); \
         INSERT INTO nabcadavred_phrase (text, language, style, done_at) \
         VALUES ('Le chat ronfle.', 'fr', 'classic', now())",
    )
    .await?;
    let zone = TimeZone::get("Europe/Paris")?;
    let now: Timestamp = "2027-01-01T11:00:00Z".parse()?;
    let voices = wanted(&db, now, &zone, false).await?;
    let wanted: Vec<(&str, bool, Timestamp)> = voices
        .iter()
        .map(|voice| (voice.text.as_str(), voice.said, voice.due))
        .collect();
    assert_eq!(
        wanted,
        [
            ("Vends théière polie.", false, ANY_TIME),
            ("Le chat ronfle.", true, ANY_TIME)
        ]
    );
    let mut preparer = Preparer::default();
    let instant = Instant::now();
    assert_eq!(
        preparer.next(&voices, none_ready, own(None), at_noon(instant, false)),
        Step::Wait(NIGHT_CHECK)
    );
    assert_eq!(
        preparer.next(&voices, none_ready, own(None), at_noon(instant, true)),
        Step::Compute(0)
    );
    Ok(())
}

/// The voice of the Rabbit Day (1.20), on by default: the phrase of the
/// year of the next one, due at its midnight in the zone of the rabbit;
/// the message of the card in its place; none once it is turned off.
#[tokio::test]
#[ignore = "needs PostgreSQL: nabweb-rs/test-web.sh"]
async fn rabbit_day_voice_postgres() -> anyhow::Result<()> {
    let db = crate::testdb::scratch_database("nabz_voix_jour_lapin").await?;
    let zone = TimeZone::get("Europe/Paris")?;
    let now: Timestamp = "2027-09-25T21:59:59Z".parse()?;
    let voices = wanted(&db, now, &zone, false).await?;
    assert_eq!(voices.len(), 1);
    assert_eq!(voices[0].text, nabvoices::RABBIT_DAY_PHRASES[3]);
    assert_eq!(voices[0].due, "2027-09-24T22:00:00Z".parse()?);
    // A second later, the next Day (2028, in Paris): its phrase.
    let after = wanted(&db, "2027-09-25T22:00:00Z".parse()?, &zone, false).await?;
    assert_eq!(after[0].text, nabvoices::RABBIT_DAY_PHRASES[0]);
    assert_eq!(after[0].due, "2028-09-22T22:00:00Z".parse()?);
    db.batch_execute("UPDATE nabbirthdayd_rabbit_day SET phrase = 'Coucou {prénom} !'")
        .await?;
    let voices = wanted(&db, now, &zone, false).await?;
    assert_eq!(voices[0].text, "Coucou {prénom} !");
    db.batch_execute("UPDATE nabbirthdayd_rabbit_day SET enabled = false")
        .await?;
    assert!(wanted(&db, now, &zone, false).await?.is_empty());
    Ok(())
}

/// A phone deleted takes its phrases (ON DELETE CASCADE); its voices are
/// no longer wanted, so the cleaning removes them; a phone that stops
/// saying a phrase, the same.
#[tokio::test]
#[ignore = "needs PostgreSQL: nabweb-rs/test-web.sh"]
async fn deleted_phone_voices_removed_postgres() -> anyhow::Result<()> {
    let db = crate::testdb::scratch_database("nabz_voix_telephone").await?;
    fill_tables(&db).await?;
    let zone = TimeZone::get("Europe/Paris")?;
    let now = Timestamp::now();
    let folder = tempfile::tempdir()?;
    for voice in wanted(&db, now, &zone, false).await? {
        touch(&voice.path(folder.path()));
    }
    assert_eq!(files(folder.path()).len(), 8);
    db.execute("DELETE FROM nabpresenced_phone WHERE name = 'Léa'", &[])
        .await?;
    let voices = wanted(&db, now, &zone, false).await?;
    remove_unused(folder.path(), &voices, SystemTime::now());
    assert_eq!(files(folder.path()).len(), 4);
    assert!(
        !voices
            .iter()
            .any(|voice| voice.text.contains("Léa !") && voice.due == ANY_TIME)
    );
    Ok(())
}

/// Two birthdays (Léa tomorrow, default wish; Tom in March, his own), two
/// scheduled messages (one said this morning), two phones: Léa says the
/// three phrases for everyone and her own, Tom says none. The Rabbit Day
/// off (its voice: `rabbit_day_voice_postgres`).
async fn fill_tables(db: &Client) -> anyhow::Result<()> {
    db.batch_execute(
        "UPDATE nabbirthdayd_rabbit_day SET enabled = false; \
         INSERT INTO nabbirthdayd_birthday (name, month, day, wish, voice_request_text, voice_error) \
         VALUES ('Léa', 12, 13, '', '', ''), ('Tom', 3, 4, 'Bravo {prénom} !', '', ''), \
         ('Faux', 4, 31, '', '', ''); \
         INSERT INTO nabmessagesd_scheduled (text, tone, at, asked_by, said) VALUES \
         ('Bonne nuit', 'calme', '2026-12-14T20:00:00Z', 'web', false), \
         ('Debout !', 'enjoue', '2026-12-12T07:00:00Z', 'web', true); \
         UPDATE nabpresenced_config SET enabled = true; \
         INSERT INTO nabpresenced_phone (name, address, speak_phrase) VALUES \
         ('Léa', 'AA:BB:CC:DD:EE:01', true), ('Tom', 'AA:BB:CC:DD:EE:02', false); \
         INSERT INTO nabpresenced_phrase (phone_id, text) \
         SELECT id, 'Salut ma {prénom}' FROM nabpresenced_phone WHERE name = 'Léa'; \
         INSERT INTO nabpresenced_phrase (phone_id, text) \
         SELECT id, 'Yo {prénom}' FROM nabpresenced_phone WHERE name = 'Tom';",
    )
    .await?;
    Ok(())
}

// ---------- The voices computed by the rabbit (1.23) ----------

/// Its own voice, ready; with the server or not.
fn own(server: Option<&'static str>) -> Makers<'static> {
    Makers {
        server,
        local: LocalState::Ready,
    }
}

/// `now`, at noon on 2027-01-01 (`night`: as the night).
fn at_noon(now: Instant, night: bool) -> Moment {
    Moment {
        now,
        wall: "2027-01-01T12:00:00Z".parse().unwrap_or_default(),
        night,
    }
}

/// The server first; failing for 6 hours, the rabbit computes, the server
/// still tried between two computations; once it answers, the server
/// again. Without a server, the rabbit at once.
#[test]
fn the_server_then_the_rabbit_after_six_hours() {
    let voices = [voice("Coucou"), voice("Bonne nuit")];
    let mut preparer = Preparer::default();
    let start = Instant::now();
    let unreachable = VoiceError::Unreachable("timeout");
    assert_eq!(
        preparer.next(
            &voices,
            none_ready,
            own(Some(SERVER)),
            at_noon(start, false)
        ),
        Step::Ask(0)
    );
    preparer.ask_failed(voices[0].key().to_owned(), &unreachable, start);
    assert_eq!(
        preparer.next(
            &voices,
            none_ready,
            own(Some(SERVER)),
            at_noon(start, false)
        ),
        Step::Wait(10 * MINUTE)
    );
    // Tried again every 10 minutes, for almost 6 hours: the server still.
    let almost = start + 6 * HOUR - MINUTE;
    preparer.ask_failed(
        voices[0].key().to_owned(),
        &unreachable,
        almost - 10 * MINUTE,
    );
    assert_eq!(
        preparer.next(
            &voices,
            none_ready,
            own(Some(SERVER)),
            at_noon(almost, false)
        ),
        Step::Ask(0)
    );
    preparer.ask_failed(voices[0].key().to_owned(), &unreachable, almost);
    let down = start + 6 * HOUR;
    assert_eq!(
        preparer.next(&voices, none_ready, own(Some(SERVER)), at_noon(down, false)),
        Step::Compute(0)
    );
    preparer.computed(voices[0].key().to_owned(), &Computed::Done, false, down);
    let first_ready = |voice: &Voice| voice.text == "Coucou";
    // The backoff of the server over: it is asked (the next voice).
    let later = almost + 10 * MINUTE;
    assert_eq!(
        preparer.next(
            &voices,
            first_ready,
            own(Some(SERVER)),
            at_noon(later, false)
        ),
        Step::Ask(1)
    );
    // Its Piper model missing while the server fails: downloaded first.
    preparer.ask_failed(voices[1].key().to_owned(), &unreachable, later);
    assert_eq!(
        preparer.next(&voices, first_ready, server(), at_noon(later, false)),
        Step::Fetch
    );
    // It answers again: the server makes the voices.
    let answered = later + 10 * MINUTE;
    preparer.asked(voices[1].key().to_owned(), 7, SERVER, answered);
    assert!(matches!(
        preparer.next(
            &voices,
            first_ready,
            own(Some(SERVER)),
            at_noon(answered, false)
        ),
        Step::Follow { id: 7, .. }
    ));
    // A card that cannot be written is not a server that fails.
    let mut preparer = Preparer::default();
    preparer.asked(voices[1].key().to_owned(), 7, SERVER, start);
    preparer.followed(&Err(VoiceError::Unreachable(AUDIO_NOT_WRITTEN)), start);
    assert!(preparer.down_since.is_none());
    // Not enrolled: the rabbit at once.
    assert_eq!(
        Preparer::default().next(&voices, none_ready, own(None), at_noon(start, false)),
        Step::Compute(0)
    );
}

/// The rabbit computes the urgent voices at once, at any hour (a message
/// said as soon as ready, due when it was written; a wish of tomorrow),
/// the others at night only.
#[test]
fn urgent_at_once_the_others_at_night() {
    let wall: Timestamp = "2027-01-01T12:00:00Z".parse().unwrap_or_default();
    let hours = |hours: i64| wall + SignedDuration::from_hours(hours);
    let voices = merge(vec![
        Voice::new("Bonjour Léa !".to_owned(), Tone::Normal, ANY_TIME, false),
        Voice::new(
            "Joyeux anniversaire".to_owned(),
            Tone::Normal,
            hours(72),
            false,
        ),
        Voice::new("Dès que prêt".to_owned(), Tone::Normal, hours(-1), false),
        Voice::new("Demain".to_owned(), Tone::Enjoue, hours(47), false),
    ]);
    let texts: Vec<&str> = voices.iter().map(|voice| voice.text.as_str()).collect();
    assert_eq!(
        texts,
        [
            "Dès que prêt",
            "Demain",
            "Joyeux anniversaire",
            "Bonjour Léa !"
        ]
    );
    let mut preparer = Preparer::default();
    let now = Instant::now();
    let made = |count: usize| move |voice: &Voice| voices_made(voice, count);
    fn voices_made(voice: &Voice, count: usize) -> bool {
        [
            "Dès que prêt",
            "Demain",
            "Joyeux anniversaire",
            "Bonjour Léa !",
        ][..count]
            .contains(&voice.text.as_str())
    }
    assert_eq!(
        preparer.next(&voices, made(0), own(None), at_noon(now, false)),
        Step::Compute(0)
    );
    assert_eq!(
        preparer.next(&voices, made(1), own(None), at_noon(now, false)),
        Step::Compute(1)
    );
    assert_eq!(
        preparer.next(&voices, made(2), own(None), at_noon(now, false)),
        Step::Wait(NIGHT_CHECK)
    );
    assert_eq!(
        preparer.next(&voices, made(2), own(None), at_noon(now, true)),
        Step::Compute(2)
    );
    assert_eq!(
        preparer.next(&voices, made(3), own(None), at_noon(now, true)),
        Step::Compute(3)
    );
    assert_eq!(
        preparer.next(&voices, made(4), own(None), at_noon(now, true)),
        Step::Idle
    );
    // The night: asleep, or from 1 am to 6 am.
    assert!(night(true, 14));
    assert!(!night(false, 0) && night(false, 1) && night(false, 5) && !night(false, 6));
}

/// The ends of a computation: a text refused, too long, or that made
/// nabz-piper fail (killed short of memory, code 1, no WAV) tried again a
/// day later, the others go on; espeak-ng missing or nabz-piper not run,
/// 10 minutes; a model that does not read downloaded again at once, unless
/// it is the one downloaded (a day).
#[test]
fn ends_of_a_computation() {
    let voices = [voice("Refusé"), voice("Suivant")];
    let now = Instant::now();
    for end in [
        Computed::Refused,
        Computed::TooLong,
        Computed::Failed("killed by a signal".to_owned()),
        Computed::Failed("exit code 1".to_owned()),
        Computed::Failed("no WAV written".to_owned()),
    ] {
        let mut preparer = Preparer::default();
        preparer.computed(voices[0].key().to_owned(), &end, false, now);
        assert_eq!(
            preparer.next(&voices, none_ready, own(None), at_noon(now, false)),
            Step::Compute(1),
            "{end:?}"
        );
        assert_eq!(
            preparer.next(
                &voices,
                none_ready,
                own(None),
                at_noon(now + 24 * HOUR, false)
            ),
            Step::Compute(0),
            "{end:?}"
        );
    }
    for (end, wait) in [
        (Computed::NoEspeak, 10 * MINUTE),
        (Computed::NotRun("not started".to_owned()), 10 * MINUTE),
        (Computed::Unreadable, 24 * HOUR),
    ] {
        let mut preparer = Preparer::default();
        preparer.computed(voices[0].key().to_owned(), &end, false, now);
        assert_eq!(
            preparer.next(&voices, none_ready, own(None), at_noon(now, false)),
            Step::Wait(wait),
            "{end:?}"
        );
    }
    // Removed: missing now, downloaded again at once, even after a failed
    // download.
    let mut preparer = Preparer::default();
    preparer.fetched(false, now);
    preparer.computed(voices[0].key().to_owned(), &Computed::Unreadable, true, now);
    let missing = Makers {
        local: LocalState::Missing,
        ..own(None)
    };
    assert_eq!(
        preparer.next(&voices, none_ready, missing, at_noon(now, false)),
        Step::Fetch
    );
    assert_eq!(Computed::TooLong.to_string(), "past its deadline");
    assert_eq!(
        Computed::Failed("exit code 1".to_owned()).to_string(),
        "exit code 1"
    );
}

/// The server failing for 6 hours is told to the web interface by a mark,
/// removed once it answers.
#[tokio::test]
async fn the_quiet_server_marked() -> anyhow::Result<()> {
    let mut preparer = Preparer::default();
    let now = Instant::now();
    preparer.ask_failed("0123".to_owned(), &VoiceError::Unreachable("dns"), now);
    assert!(!preparer.server_quiet(now + 6 * HOUR - MINUTE));
    assert!(preparer.server_quiet(now + 6 * HOUR));
    let dir = tempfile::tempdir()?;
    let piper_dir = dir.path().join("voix-piper");
    mark_server_quiet(&piper_dir, true).await;
    assert!(nabvoices::server_quiet(&piper_dir));
    preparer.asked("0123".to_owned(), 7, SERVER, now + 7 * HOUR);
    assert!(!preparer.server_quiet(now + 7 * HOUR));
    mark_server_quiet(&piper_dir, false).await;
    assert!(!nabvoices::server_quiet(&piper_dir));
    Ok(())
}

/// The voices computed with another Piper model (another language) are
/// removed, whoever makes the voices; those of the server kept.
#[test]
fn voices_of_another_model_removed() -> anyhow::Result<()> {
    let folder = tempfile::tempdir()?;
    let dir = folder.path();
    let french = wav(&voice("Bonjour"), dir, 10)?;
    let server = voice("Du serveur").file(dir, Origin::Server);
    touch(&server);
    forget_other_model(dir, "fr_FR-siwis-medium");
    assert!(!french.exists(), "no mark yet: made with an unknown model");
    let french = wav(&voice("Bonjour"), dir, 10)?;
    forget_other_model(dir, "fr_FR-siwis-medium");
    assert!(french.exists());
    forget_other_model(dir, "de_DE-thorsten-medium");
    assert!(!french.exists() && server.exists());
    assert_eq!(
        std::fs::read_to_string(dir.join(COMPUTED_WITH))?,
        "de_DE-thorsten-medium"
    );
    Ok(())
}

/// The voice of its language is downloaded when the rabbit must compute
/// itself (no server, or failing for 6 hours), missing or half there; a
/// failure tried again an hour later. Not with a server that answers, nor
/// when only espeak-ng is missing.
#[test]
fn the_voice_downloaded_when_needed() {
    let voices = [voice("Coucou")];
    let now = Instant::now();
    let with = |server, local| Makers {
        local,
        ..own(server)
    };
    for local in [LocalState::Missing, LocalState::Downloading(99)] {
        let mut preparer = Preparer::default();
        assert_eq!(
            preparer.next(&voices, none_ready, with(None, local), at_noon(now, false)),
            Step::Fetch
        );
        preparer.fetched(false, now);
        assert_eq!(
            preparer.next(
                &voices,
                none_ready,
                with(None, local),
                at_noon(now + MINUTE, false)
            ),
            Step::Wait(HOUR - MINUTE)
        );
        assert_eq!(
            preparer.next(
                &voices,
                none_ready,
                with(None, local),
                at_noon(now + HOUR, false)
            ),
            Step::Fetch
        );
        // A server that answers: no download.
        assert_eq!(
            Preparer::default().next(
                &voices,
                none_ready,
                with(Some(SERVER), local),
                at_noon(now, false)
            ),
            Step::Ask(0)
        );
    }
    // Failing for 6 hours: downloaded.
    let mut preparer = Preparer::default();
    preparer.ask_failed(
        voices[0].key().to_owned(),
        &VoiceError::Unreachable("dns"),
        now,
    );
    let missing = with(Some(SERVER), LocalState::Missing);
    assert_eq!(
        preparer.next(&voices, none_ready, missing, at_noon(now + 6 * HOUR, false)),
        Step::Fetch
    );
    // espeak-ng missing: nothing to download, nothing computed; looked
    // for again later (installed after nabz started).
    assert_eq!(
        Preparer::default().next(
            &voices,
            none_ready,
            with(None, LocalState::NoEspeak),
            at_noon(now, false)
        ),
        Step::Wait(BACKOFF)
    );
}

/// Sets the date of `path` to `days` ago.
fn aged(path: &Path, days: u64) -> std::io::Result<()> {
    let date = SystemTime::now() - Duration::from_secs(days * 24 * 3600);
    std::fs::File::open(path)?.set_modified(date)
}

fn wav(voice: &Voice, folder: &Path, size: u64) -> std::io::Result<PathBuf> {
    let path = voice.file(folder, Origin::Rabbit);
    std::fs::File::create(&path)?.set_len(size)?;
    Ok(path)
}

/// The voices computed by the rabbit no longer wanted are kept 400 days
/// after they were last wanted (those wanted renewed), within 150 MB, the
/// oldest removed first; those of the server, and unfinished ones, as
/// before.
#[test]
fn computed_voices_kept_a_while() -> anyhow::Result<()> {
    let folder = tempfile::tempdir()?;
    let dir = folder.path();
    let wanted = voice("Voulue");
    let wanted_wav = wav(&wanted, dir, 10)?;
    aged(&wanted_wav, 3)?;
    let recent = wav(&voice("Vœux 2026"), dir, 10)?;
    aged(&recent, 399)?;
    let old = wav(&voice("Vœux 2025"), dir, 10)?;
    aged(&old, 401)?;
    let server = voice("Du serveur").file(dir, Origin::Server);
    touch(&server);
    let computing = voice("En calcul")
        .file(dir, Origin::Rabbit)
        .with_extension("wav.part");
    touch(&computing);
    remove_unused(dir, std::slice::from_ref(&wanted), SystemTime::now());
    assert!(wanted_wav.exists() && recent.exists());
    assert!(!old.exists() && !server.exists() && !computing.exists());
    let renewed = std::fs::metadata(&wanted_wav)?.modified()?;
    assert!(age(SystemTime::now(), renewed) < HOUR);
    // Beyond 150 MB, the oldest removed first, until they fit.
    const MB: u64 = 1024 * 1024;
    let sizes = [
        ("Un", 3, 70 * MB),
        ("Deux", 2, 70 * MB),
        ("Trois", 1, 20 * MB),
    ];
    let mut paths = Vec::new();
    for (text, days, size) in sizes {
        let path = wav(&voice(text), dir, size)?;
        aged(&path, days)?;
        paths.push(path);
    }
    remove_unused(dir, std::slice::from_ref(&wanted), SystemTime::now());
    assert!(!recent.exists() && !paths[0].exists(), "the oldest removed");
    assert!(paths[1].exists() && paths[2].exists() && wanted_wav.exists());
    // The voices a new language replaces: every computed one.
    remove_computed(dir);
    assert!(files(dir).is_empty(), "{:?}", files(dir));
    Ok(())
}

/// nabz stopped while a voice was computed: its unfinished WAV removed at
/// the first cleaning, the voice computed again.
#[test]
fn computation_lost_at_restart_is_made_again() -> anyhow::Result<()> {
    let folder = tempfile::tempdir()?;
    let voices = [voice("Bonjour Léa !")];
    let part = voices[0]
        .file(folder.path(), Origin::Rabbit)
        .with_extension("wav.part");
    touch(&part);
    remove_unused(folder.path(), &voices, SystemTime::now());
    assert!(files(folder.path()).is_empty());
    let ready = |voice: &Voice| voice.ready(folder.path());
    assert_eq!(
        Preparer::default().next(&voices, ready, own(None), at_noon(Instant::now(), false)),
        Step::Compute(0)
    );
    Ok(())
}

/// A round without a server: the Piper model checked (a damaged one
/// removed, to be downloaded again), then the voice computed by nabz-piper
/// (a fake one) into its WAV, even with a reload of the settings
/// meanwhile; then ready, nothing more; played by the same resource as the
/// server's.
#[tokio::test]
async fn a_voice_computed_by_the_rabbit() -> anyhow::Result<()> {
    let folder = tempfile::tempdir()?;
    let voices_dir = folder.path().join("voices");
    let tools = Tools::new(crate::piper::tests::fake_piper(folder.path(), 0, 0)?);
    let (model_bytes, config) = (b"onnx".as_slice(), b"{}".as_slice());
    let model = crate::piper::tests::voice_of(
        "https://voix.example.org",
        "fr_FR-essai",
        model_bytes,
        config,
    );
    let local = tools.local(folder.path(), Some(model));
    std::fs::write(model.model_path(folder.path()), b"abim")?;
    std::fs::write(model.config_path(folder.path()), config)?;
    let voices = [voice_in("Bonne nuit", Tone::Calme)];
    let (http, enrolment) = (voice::http_client()?, Enrolment::default());
    let (_ring, mut rings) = watch::channel(());
    let (reload_sender, mut reload) = watch::channel(());
    let mut preparer = Preparer::default();
    preparer.fetched(false, Instant::now());
    let mut round = async |preparer: &mut Preparer| {
        advance(
            preparer,
            &voices,
            &voices_dir,
            &http,
            &enrolment,
            &local,
            LocalState::Ready,
            false,
            &mut rings,
            &mut reload,
        )
        .await
    };
    // Damaged: removed, downloaded again at once.
    assert_eq!(round(&mut preparer).await?, Some(Duration::ZERO));
    assert!(!model.model_path(folder.path()).exists());
    assert!(preparer.fetch_until.is_none() && preparer.checked.is_none());
    std::fs::write(model.model_path(folder.path()), model_bytes)?;
    std::fs::write(model.config_path(folder.path()), config)?;
    reload_sender.send_replace(());
    let mut waits = Vec::new();
    for _ in 0..2 {
        waits.push(round(&mut preparer).await?);
    }
    assert_eq!(waits, [Some(Duration::ZERO), None]);
    assert_eq!(preparer.checked, Some("fr_FR-essai"));
    assert_eq!(files(&voices_dir), [format!("{}.wav", voices[0].key())]);
    assert_eq!(
        nabvoices::ready(&voices_dir, "Bonne nuit", Tone::Calme),
        Some(nabvoices::resource("Bonne nuit", Tone::Calme))
    );
    Ok(())
}
