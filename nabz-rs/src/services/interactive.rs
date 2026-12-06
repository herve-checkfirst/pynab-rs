//! Interactive services: the Magic 8 Ball and the interactive books
//! (replace the Python daemons nab8balld and nabbookd).
//!
//! While they run, they take the rabbit's events for themselves (nabd's
//! interactive mode). Each one has its own connection to nabd, like in
//! pynab: entering and leaving the interactive mode never changes the
//! subscriptions of the other services.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use serde_json::{Value, json};
use tokio::sync::watch;
use tokio_postgres::Client;

use super::{TAG_LANGS, lang_prefix};
use crate::nabd::{self, Event, Nabd, on_own_connection};

// ---------- Magic 8 Ball ----------

/// Answer of the 8 ball, in the rabbit's language or a tag's one.
pub fn eightball_answer(lang: &str) -> Value {
    json!({
        "type": "message",
        "body": [{"audio": [format!("{}nab8balld/answers/*.mp3", lang_prefix(lang))]}],
        "request_id": "play-answer",
    })
}

/// Language of a Magic 8 Ball tag (first byte, nab8balld/rfid_data.py).
pub fn eightball_tag_lang(data: Option<&str>) -> &'static str {
    data.and_then(|data| data.as_bytes().first())
        .and_then(|byte| TAG_LANGS.get(usize::from(*byte)))
        .copied()
        .unwrap_or("")
}

/// Ears of the 8 ball while it listens to the question.
const LISTEN_CHOREOGRAPHY: &str = "data:application/x-nabaztag-mtl-choreography;base64,AAcA/wD/AAAABwEAAAAAAAAHAgAAAAAAAAcDAAAAAAA=";
/// The question ends after this delay even if the button is not released.
const QUESTION_TIMEOUT: Duration = Duration::from_secs(10);

/// What the Magic 8 Ball does after an event.
#[derive(Debug, Clone, PartialEq)]
enum EightBallAction {
    Send(Value),
    /// Back to the idle mode, with the subscriptions of the card.
    Listen,
}

/// The Magic 8 Ball (pure): waiting for a question, or listening to one.
#[derive(Debug, Default)]
struct EightBall {
    /// The interactive mode was granted: the question is being asked.
    interactive: bool,
    /// End of the question (release forgotten); None when no question.
    deadline: Option<tokio::time::Instant>,
}

impl EightBall {
    fn handle(&mut self, event: Event, now: tokio::time::Instant) -> Vec<EightBallAction> {
        match event {
            Event::Button(button) if button == "click_and_hold" && !self.interactive => {
                self.deadline = Some(now + QUESTION_TIMEOUT);
                vec![EightBallAction::Send(json!({
                    "type": "mode", "mode": "interactive", "events": ["button"], "request_id": "set-interactive",
                }))]
            }
            Event::Response { request_id, status } if request_id == "set-interactive" => {
                // Granted too late (the question timed out) or refused: back to idle.
                if status != "ok" || self.deadline.is_none() {
                    self.deadline = None;
                    return vec![EightBallAction::Listen];
                }
                self.interactive = true;
                vec![EightBallAction::Send(command(
                    "nab8balld/listen.mp3",
                    Some(LISTEN_CHOREOGRAPHY),
                    Some("play-listen"),
                ))]
            }
            Event::Button(button) if self.interactive && button == "up" => {
                self.deadline = None;
                self.interactive = false;
                vec![
                    EightBallAction::Send(command(
                        "nab8balld/acquired.mp3",
                        None,
                        Some("play-acquired"),
                    )),
                    EightBallAction::Send(eightball_answer("")),
                    EightBallAction::Listen,
                ]
            }
            Event::Asr { intent, .. } if intent == "nab8balld/8ball" => {
                vec![EightBallAction::Send(eightball_answer(""))]
            }
            Event::Rfid { app, data, .. } if app == "nab8balld" => vec![EightBallAction::Send(
                eightball_answer(eightball_tag_lang(data.as_deref())),
            )],
            _ => Vec::new(),
        }
    }

    /// The deadline passed: as if the button were released.
    fn timeout(&mut self, now: tokio::time::Instant) -> Vec<EightBallAction> {
        // Cleared even when not interactive (mode not granted yet): a
        // deadline in the past would wake the loop again at once.
        self.deadline = None;
        self.handle(Event::Button("up".to_owned()), now)
    }
}

/// Click and hold the button, ask the question, release: the answer.
pub async fn eightball(db: Arc<Client>, mut reload: watch::Receiver<()>) -> Result<()> {
    on_own_connection(
        &["asr/nab8balld", "rfid/nab8balld"],
        |nabd, mut events| async move {
            let listen = |enabled: bool| {
                let nabd = Arc::clone(&nabd);
                async move {
                    // The button only when the service is enabled on its card.
                    let subscriptions: &[&str] = if enabled {
                        &["button", "asr/nab8balld", "rfid/nab8balld"]
                    } else {
                        &["asr/nab8balld", "rfid/nab8balld"]
                    };
                    nabd.set_events(subscriptions, "idle-button").await
                }
            };
            let enabled = |db: Arc<Client>| async move {
                let row = db
                    .query_opt("SELECT enabled FROM nab8balld_config WHERE id = 1", &[])
                    .await?;
                Ok::<bool, anyhow::Error>(match row {
                    Some(row) => row.try_get(0)?,
                    None => true,
                })
            };
            listen(enabled(Arc::clone(&db)).await?).await?;
            let mut ball = EightBall::default();
            loop {
                let deadline = ball.deadline;
                let timeout = async {
                    match deadline {
                        Some(deadline) => tokio::time::sleep_until(deadline).await,
                        None => std::future::pending().await,
                    }
                };
                let actions = tokio::select! {
                    changed = reload.changed() => {
                        changed?;
                        if ball.interactive {
                            continue;
                        }
                        vec![EightBallAction::Listen]
                    }
                    () = timeout => ball.timeout(tokio::time::Instant::now()),
                    event = nabd::next_event(&mut events) => match event {
                        Some(event) => ball.handle(event, tokio::time::Instant::now()),
                        None => return Ok(()),
                    },
                };
                for action in actions {
                    match action {
                        EightBallAction::Send(packet) => nabd.send(&packet).await?,
                        EightBallAction::Listen => listen(enabled(Arc::clone(&db)).await?).await?,
                    }
                }
            }
        },
    )
    .await
}

// ---------- Interactive books ----------

/// Audio books, under [`DATA_DIR`](super::DATA_DIR).
const BOOKS_DIR: &str = "nabbookd/sounds/nabbookd/books";
/// The usual introduction of a book.
const INTRO: (&str, &str) = ("nabbookd/intro.mp3", "nabbookd/intro.chor");
/// Resuming a book at its bookmark: pynab's intro-bookmark sound (French
/// only), else the usual introduction (the first resource found wins).
const INTRO_BOOKMARK: (&str, &str) = (
    "nabbookd/intro-bookmark.mp3;nabbookd/intro.mp3",
    "nabbookd/intro-bookmark.chor;nabbookd/intro.chor",
);

/// Where each book was left (pynab #121): the chapter being read, by book
/// and voice. Saved at the start of each chapter after the first, removed
/// at the first chapter and at the end of the book; an interrupted book
/// resumes at the start of its chapter.
pub enum Bookmarks {
    /// Table nabbookd_bookmark (migration 0003_bookmarks of nabweb-rs).
    Database(Arc<Client>),
    /// Fast tests of the reading (the table has its own test).
    #[cfg(test)]
    Memory(std::sync::Mutex<std::collections::HashMap<(String, String), i32>>),
}

impl Bookmarks {
    /// The chapter to resume at, if any: a bookmark at chapter 1 (written
    /// by hand) is no resumption.
    async fn load(&self, book: &Book) -> Option<u32> {
        let chapter = self.read(book).await?;
        u32::try_from(chapter).ok().filter(|chapter| *chapter > 1)
    }

    /// The book is at its chapter: saved from chapter 2 (no bookmark before).
    async fn save(&self, book: &Book) {
        match i32::try_from(book.chapter) {
            Ok(chapter) if chapter > 1 => self.write(book, chapter).await,
            _ => self.forget(book).await,
        }
    }

    // ---- The store, without rules.

    async fn read(&self, book: &Book) -> Option<i32> {
        match self {
            Bookmarks::Database(db) => db
                .query_opt(
                    "SELECT chapter FROM nabbookd_bookmark WHERE isbn = $1 AND voice = $2",
                    &[&book.isbn, &book.voice],
                )
                .await
                .inspect_err(|error| tracing::warn!(%error, "books: reading a bookmark"))
                .ok()??
                .try_get(0)
                .ok(),
            #[cfg(test)]
            Bookmarks::Memory(marks) => marks.lock().ok()?.get(&book.key()).copied(),
        }
    }

    async fn write(&self, book: &Book, chapter: i32) {
        match self {
            Bookmarks::Database(db) => {
                if let Err(error) = db
                    .execute(
                        "INSERT INTO nabbookd_bookmark (isbn, voice, chapter, updated_at) \
                         VALUES ($1, $2, $3, now()) ON CONFLICT (isbn, voice) \
                         DO UPDATE SET chapter = $3, updated_at = now()",
                        &[&book.isbn, &book.voice, &chapter],
                    )
                    .await
                {
                    tracing::warn!(%error, "books: saving a bookmark");
                }
            }
            #[cfg(test)]
            Bookmarks::Memory(marks) => {
                if let Ok(mut marks) = marks.lock() {
                    marks.insert(book.key(), chapter);
                }
            }
        }
    }

    async fn forget(&self, book: &Book) {
        match self {
            Bookmarks::Database(db) => {
                if let Err(error) = db
                    .execute(
                        "DELETE FROM nabbookd_bookmark WHERE isbn = $1 AND voice = $2",
                        &[&book.isbn, &book.voice],
                    )
                    .await
                {
                    tracing::warn!(%error, "books: removing a bookmark");
                }
            }
            #[cfg(test)]
            Bookmarks::Memory(marks) => {
                if let Ok(mut marks) = marks.lock() {
                    marks.remove(&book.key());
                }
            }
        }
    }
}

/// Book of a tag: (voice, ISBN), as written by the card ("voice/isbn").
pub fn book_tag(data: &str) -> Option<(String, String)> {
    let (voice, isbn) = data.split_once('/')?;
    let isbn_ok =
        (isbn.len() == 10 || isbn.len() == 13) && isbn.bytes().all(|b| b.is_ascii_digit());
    // At most MAX_VOICE characters: the column of the bookmarks.
    let voice_ok = !voice.is_empty()
        && voice.chars().count() <= MAX_VOICE
        && !voice.contains('/')
        && !voice.starts_with('.');
    (isbn_ok && voice_ok).then(|| (voice.to_owned(), isbn.to_owned()))
}

/// Where the reading is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BookState {
    Idle,
    /// The rabbit is busy with something else.
    Busy,
    StartingInteractive,
    Intro,
    Reading,
    Backward,
    Forward,
    Outro,
}

/// Longest voice of a book (column `voice` of nabbookd_bookmark).
const MAX_VOICE: usize = 64;

struct Book {
    voice: String,
    isbn: String,
    chapter: u32,
    /// Resumed at its bookmark (during the introduction).
    resumed: bool,
}

impl Book {
    /// The file of a chapter of this book.
    fn chapter_file(&self, books: &Path, chapter: u32) -> std::path::PathBuf {
        books
            .join(&self.isbn)
            .join(&self.voice)
            .join(format!("{chapter}.mp3"))
    }

    #[cfg(test)]
    fn key(&self) -> (String, String) {
        (self.isbn.clone(), self.voice.clone())
    }
}

fn command(audio: &str, choreography: Option<&str>, request_id: Option<&str>) -> Value {
    let mut step = json!({"audio": [audio]});
    if let Some(choreography) = choreography {
        step["choreography"] = json!(choreography);
    }
    let mut packet = json!({"type": "command", "sequence": [step]});
    if let Some(request_id) = request_id {
        packet["request_id"] = json!(request_id);
    }
    packet
}

fn has_more_voices(books: &Path, isbn: &str) -> bool {
    std::fs::read_dir(books.join(isbn))
        .map(|entries| {
            entries
                .flatten()
                .filter(|entry| entry.path().is_dir())
                .count()
                > 1
        })
        .unwrap_or(false)
}

/// Next chapter, or the end of the book; returns the new state.
async fn next_chapter(
    nabd: &Nabd,
    book: &mut Book,
    books: &Path,
    bookmarks: &Bookmarks,
) -> Result<BookState> {
    book.chapter += 1;
    let relative = format!(
        "nabbookd/books/{}/{}/{}.mp3",
        book.isbn, book.voice, book.chapter
    );
    if book.chapter_file(books, book.chapter).is_file() {
        nabd.send(&command(&relative, None, Some("reading")))
            .await?;
        bookmarks.save(book).await;
        return Ok(BookState::Reading);
    }
    // The end of the book: read again from the start next time.
    bookmarks.forget(book).await;
    let outro = if has_more_voices(books, &book.isbn) {
        "outro-alt"
    } else {
        "outro-noalt"
    };
    nabd.send(&command(
        &format!("nabbookd/{outro}.mp3"),
        Some(&format!("nabbookd/{outro}.chor")),
        Some("outro"),
    ))
    .await?;
    Ok(BookState::Outro)
}

async fn leave(nabd: &Nabd, abort_sound: bool) -> Result<BookState> {
    if abort_sound {
        nabd.send(&crate::actions::abort_packet(&super::expires_in(1)))
            .await?;
    }
    nabd.set_events(&["rfid/nabbookd"], "idle").await?;
    Ok(BookState::Idle)
}

async fn cancel(nabd: &Nabd, request_id: &str) -> Result<()> {
    nabd.send(&json!({"type": "cancel", "request_id": request_id}))
        .await
}

/// Next state of the reading after an event.
async fn book_step(
    nabd: &Nabd,
    state: BookState,
    event: &Event,
    book: &mut Book,
    books: &Path,
    bookmarks: &Bookmarks,
) -> Result<BookState> {
    let click = matches!(event, Event::Button(button) if button == "click");
    let response = |id: &str| matches!(event, Event::Response { request_id, status } if request_id == id && status == "ok");
    Ok(match state {
        BookState::Idle => match event {
            Event::State(rabbit) if rabbit != "idle" => BookState::Busy,
            Event::Rfid {
                app,
                data: Some(data),
                ..
            } if app == "nabbookd" => match book_tag(data) {
                Some((voice, isbn)) => {
                    *book = Book {
                        voice,
                        isbn,
                        chapter: 0,
                        resumed: false,
                    };
                    // At its bookmark: the next chapter is the one left. A
                    // chapter no longer there (the book changed): from the
                    // start.
                    if let Some(chapter) = bookmarks.load(book).await {
                        if book.chapter_file(books, chapter).is_file() {
                            book.chapter = chapter - 1;
                            book.resumed = true;
                        } else {
                            bookmarks.forget(book).await;
                        }
                    }
                    nabd.send(&json!({
                        "type": "mode", "mode": "interactive", "events": ["button", "ears"], "request_id": "mode",
                    }))
                    .await?;
                    BookState::StartingInteractive
                }
                None => BookState::Idle,
            },
            _ => BookState::Idle,
        },
        BookState::Busy => match event {
            Event::State(rabbit) if rabbit == "idle" => BookState::Idle,
            _ => BookState::Busy,
        },
        BookState::StartingInteractive if response("mode") => {
            let (intro, choreography) = if book.resumed { INTRO_BOOKMARK } else { INTRO };
            nabd.send(&command(intro, Some(choreography), Some("intro")))
                .await?;
            BookState::Intro
        }
        // The interactive mode was refused: nothing to read.
        BookState::StartingInteractive if matches!(event, Event::Response { request_id, .. } if request_id == "mode") => {
            BookState::Idle
        }
        BookState::StartingInteractive if click => leave(nabd, true).await?,
        BookState::Intro if response("intro") => {
            book.resumed = false;
            next_chapter(nabd, book, books, bookmarks).await?
        }
        // A click while it announces the resumption: from the start.
        BookState::Intro if click && book.resumed => {
            cancel(nabd, "intro").await?;
            book.chapter = 0;
            book.resumed = false;
            next_chapter(nabd, book, books, bookmarks).await?
        }
        BookState::Intro if click => {
            cancel(nabd, "intro").await?;
            leave(nabd, true).await?
        }
        BookState::Reading if response("reading") => {
            next_chapter(nabd, book, books, bookmarks).await?
        }
        BookState::Reading if click => {
            cancel(nabd, "reading").await?;
            nabd.send(&json!({
                "type": "command",
                "sequence": [
                    {"audio": ["nabd/abort.wav"]},
                    {"audio": ["nabbookd/interrupt.mp3"], "choreography": "nabbookd/interrupt.chor"},
                ],
                "request_id": "outro",
            }))
            .await?;
            BookState::Outro
        }
        BookState::Reading => match event {
            Event::Ear(ear) if ear == "left" => {
                cancel(nabd, "reading").await?;
                BookState::Backward
            }
            Event::Ear(ear) if ear == "right" => {
                cancel(nabd, "reading").await?;
                BookState::Forward
            }
            _ => BookState::Reading,
        },
        BookState::Backward | BookState::Forward => match event {
            Event::Response { request_id, .. } if request_id == "reading" => {
                let sound = if state == BookState::Backward {
                    "previous"
                } else {
                    "next"
                };
                nabd.send(&command(
                    &format!("nabbookd/{sound}.mp3"),
                    None,
                    Some("feedback"),
                ))
                .await?;
                state
            }
            Event::Response { request_id, .. } if request_id == "feedback" => {
                if state == BookState::Backward {
                    // Back to the start of the previous chapter.
                    book.chapter = book.chapter.saturating_sub(2);
                }
                next_chapter(nabd, book, books, bookmarks).await?
            }
            _ => state,
        },
        BookState::Outro if response("outro") => leave(nabd, false).await?,
        BookState::Outro if click => {
            cancel(nabd, "outro").await?;
            leave(nabd, true).await?
        }
        other => other,
    })
}

/// Put a book's tag on the nose: the rabbit reads it, chapter after
/// chapter, from its bookmark if it was left before the end; the ears go
/// back or forward, the button stops (and, while the resumption is
/// announced, starts again from the beginning).
pub async fn books(db: Arc<Client>) -> Result<()> {
    on_own_connection(&["rfid/nabbookd"], |nabd, mut events| async move {
        let books = &super::data_path(BOOKS_DIR);
        let bookmarks = Bookmarks::Database(db);
        let mut state = BookState::Idle;
        let mut book = Book {
            voice: String::new(),
            isbn: String::new(),
            chapter: 0,
            resumed: false,
        };
        while let Some(event) = nabd::next_event(&mut events).await {
            state = book_step(&nabd, state, &event, &mut book, books, &bookmarks).await?;
        }
        Ok(())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eightball_tags_and_answers() {
        assert_eq!(eightball_tag_lang(None), "");
        assert_eq!(eightball_tag_lang(Some("\u{1}")), "fr_FR");
        assert_eq!(eightball_tag_lang(Some("\u{20}")), "");
        assert_eq!(
            eightball_answer("")["body"][0]["audio"][0],
            "nab8balld/answers/*.mp3"
        );
        assert_eq!(
            eightball_answer("fr_FR")["body"][0]["audio"][0],
            "fr_FR/nab8balld/answers/*.mp3"
        );
    }

    #[test]
    fn boule_magique_a_la_voix() {
        let now = tokio::time::Instant::now();
        let mut ball = EightBall::default();
        let voice = |intent: &str| Event::Asr {
            intent: intent.to_owned(),
            date: None,
        };
        assert_eq!(
            ball.handle(voice("nab8balld/8ball"), now),
            vec![EightBallAction::Send(eightball_answer(""))]
        );
        assert!(!ball.interactive);
        assert_eq!(ball.handle(voice("nabclockd/clock"), now), vec![]);
    }

    #[test]
    fn delai_boule_magique_hors_interactif_ne_boucle_pas() {
        let now = tokio::time::Instant::now();
        let mut ball = EightBall::default();
        let actions = ball.handle(Event::Button("click_and_hold".to_owned()), now);
        assert_eq!(actions.len(), 1);
        assert_eq!(ball.deadline, Some(now + QUESTION_TIMEOUT));
        // nabd never granted the interactive mode: the deadline passes.
        assert_eq!(ball.timeout(now + QUESTION_TIMEOUT), vec![]);
        assert_eq!(ball.deadline, None);
        assert!(!ball.interactive);
        // Granted too late: back to idle, not stuck in the interactive mode.
        let late = Event::Response {
            request_id: "set-interactive".to_owned(),
            status: "ok".to_owned(),
        };
        assert_eq!(ball.handle(late, now), vec![EightBallAction::Listen]);
        assert!(!ball.interactive);
    }

    #[test]
    fn boule_magique_mode_refuse() {
        let now = tokio::time::Instant::now();
        let mut ball = EightBall::default();
        ball.handle(Event::Button("click_and_hold".to_owned()), now);
        let refused = Event::Response {
            request_id: "set-interactive".to_owned(),
            status: "error".to_owned(),
        };
        assert_eq!(ball.handle(refused, now), vec![EightBallAction::Listen]);
        assert!(!ball.interactive);
        assert_eq!(ball.deadline, None);
    }

    #[test]
    fn boule_magique_question_puis_reponse() {
        let now = tokio::time::Instant::now();
        let mut ball = EightBall::default();
        ball.handle(Event::Button("click_and_hold".to_owned()), now);
        let granted = Event::Response {
            request_id: "set-interactive".to_owned(),
            status: "ok".to_owned(),
        };
        assert_eq!(ball.handle(granted, now).len(), 1);
        assert!(ball.interactive);
        let actions = ball.timeout(now + QUESTION_TIMEOUT);
        assert_eq!(
            actions.get(1),
            Some(&EightBallAction::Send(eightball_answer("")))
        );
        assert_eq!(actions.last(), Some(&EightBallAction::Listen));
        assert!(!ball.interactive);
        assert_eq!(ball.deadline, None);
    }

    /// A connection to a fake nabd, and the fake's side of it.
    async fn fake_nabd() -> Result<(Nabd, tokio::net::TcpStream)> {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?.to_string();
        let (connected, accepted) = tokio::join!(Nabd::connect(&address, &[]), listener.accept());
        let (nabd, _state, _reader) = connected?;
        Ok((nabd, accepted?.0))
    }

    #[tokio::test]
    async fn livre_mode_refuse_revient_a_idle() -> Result<()> {
        let (nabd, _fake) = fake_nabd().await?;
        let books = tempfile::tempdir()?;
        let bookmarks = Bookmarks::Memory(Default::default());
        let mut book = Book {
            voice: "lea".to_owned(),
            isbn: "9782070548064".to_owned(),
            chapter: 0,
            resumed: false,
        };
        let refused = Event::Response {
            request_id: "mode".to_owned(),
            status: "error".to_owned(),
        };
        let state = book_step(
            &nabd,
            BookState::StartingInteractive,
            &refused,
            &mut book,
            books.path(),
            &bookmarks,
        )
        .await?;
        assert_eq!(state, BookState::Idle);
        let granted = Event::Response {
            request_id: "mode".to_owned(),
            status: "ok".to_owned(),
        };
        let state = book_step(
            &nabd,
            BookState::StartingInteractive,
            &granted,
            &mut book,
            books.path(),
            &bookmarks,
        )
        .await?;
        assert_eq!(state, BookState::Intro);
        Ok(())
    }

    /// A book of `chapters` chapters, for the voice lea.
    fn book_files(chapters: u32) -> Result<tempfile::TempDir> {
        let books = tempfile::tempdir()?;
        let voice = books.path().join("9782070548064/lea");
        std::fs::create_dir_all(&voice)?;
        for chapter in 1..=chapters {
            std::fs::write(voice.join(format!("{chapter}.mp3")), b"ID3")?;
        }
        Ok(books)
    }

    /// The packets the service sent, read up to the first holding `needle`.
    async fn sent_until(
        lines: &mut tokio::io::Lines<tokio::io::BufReader<tokio::net::TcpStream>>,
        needle: &str,
    ) -> Result<String> {
        loop {
            let line = tokio::time::timeout(Duration::from_secs(2), lines.next_line())
                .await??
                .ok_or_else(|| anyhow::anyhow!("connection closed"))?;
            if line.contains(needle) {
                return Ok(line);
            }
        }
    }

    /// pynab #121: a book left in the middle resumes at the start of its
    /// chapter, announced by the bookmark introduction; read to the end, it
    /// starts again from the beginning.
    #[tokio::test]
    async fn livre_repris_a_son_signet() -> Result<()> {
        use tokio::io::AsyncBufReadExt;
        let (nabd, fake) = fake_nabd().await?;
        let mut sent = tokio::io::BufReader::new(fake).lines();
        let books = book_files(3)?;
        let bookmarks = Bookmarks::Memory(Default::default());
        let mut book = Book {
            voice: String::new(),
            isbn: String::new(),
            chapter: 0,
            resumed: false,
        };
        let ok = |id: &str| Event::Response {
            request_id: id.to_owned(),
            status: "ok".to_owned(),
        };
        let tag = Event::Rfid {
            app: "nabbookd".to_owned(),
            uid: "d0:02".to_owned(),
            data: Some("lea/9782070548064".to_owned()),
        };
        let click = Event::Button("click".to_owned());
        let mut state = BookState::Idle;
        macro_rules! step {
            ($state:expr, $event:expr) => {
                book_step(&nabd, $state, &$event, &mut book, books.path(), &bookmarks)
            };
        }
        // Read chapters 1 and 2, then stopped.
        for event in [
            tag.clone(),
            ok("mode"),
            ok("intro"),
            ok("reading"),
            click.clone(),
            ok("outro"),
        ] {
            state = step!(state, event).await?;
        }
        assert_eq!(state, BookState::Idle);
        sent_until(&mut sent, "books/9782070548064/lea/2.mp3").await?;
        // Back: the bookmark introduction, then chapter 2.
        for event in [tag.clone(), ok("mode")] {
            state = step!(state, event).await?;
        }
        assert!(
            sent_until(&mut sent, "intro")
                .await?
                .contains("intro-bookmark.mp3;nabbookd/intro.mp3")
        );
        state = step!(state, ok("intro")).await?;
        sent_until(&mut sent, "lea/2.mp3").await?;
        // To the end: the bookmark goes.
        for event in [ok("reading"), ok("reading"), ok("outro")] {
            state = step!(state, event).await?;
        }
        sent_until(&mut sent, "outro-noalt").await?;
        assert_eq!(state, BookState::Idle);
        for event in [tag.clone(), ok("mode")] {
            state = step!(state, event).await?;
        }
        let intro = sent_until(&mut sent, "intro").await?;
        assert!(!intro.contains("intro-bookmark"), "{intro}");
        Ok(())
    }

    /// A click while the resumption is announced: from the first chapter.
    #[tokio::test]
    async fn livre_repris_puis_recommence() -> Result<()> {
        use tokio::io::AsyncBufReadExt;
        let (nabd, fake) = fake_nabd().await?;
        let mut sent = tokio::io::BufReader::new(fake).lines();
        let books = book_files(3)?;
        let bookmarks = Bookmarks::Memory(Default::default());
        let mut book = Book {
            voice: "lea".to_owned(),
            isbn: "9782070548064".to_owned(),
            chapter: 0,
            resumed: false,
        };
        bookmarks.write(&book, 3).await;
        let tag = Event::Rfid {
            app: "nabbookd".to_owned(),
            uid: "d0:02".to_owned(),
            data: Some("lea/9782070548064".to_owned()),
        };
        let mut state = BookState::Idle;
        for event in [
            tag,
            Event::Response {
                request_id: "mode".to_owned(),
                status: "ok".to_owned(),
            },
            Event::Button("click".to_owned()),
        ] {
            state = book_step(&nabd, state, &event, &mut book, books.path(), &bookmarks).await?;
        }
        assert_eq!(state, BookState::Reading);
        sent_until(&mut sent, "lea/1.mp3").await?;
        assert_eq!(bookmarks.load(&book).await, None);
        Ok(())
    }

    #[test]
    fn book_tags() {
        assert_eq!(
            book_tag("lea/9782070548064"),
            Some(("lea".to_owned(), "9782070548064".to_owned()))
        );
        assert_eq!(
            book_tag("lea/2070548064"),
            Some(("lea".to_owned(), "2070548064".to_owned()))
        );
        assert_eq!(book_tag("../9782070548064"), None);
        assert_eq!(book_tag(".cache/9782070548064"), None);
        assert_eq!(book_tag("lea/978207054806X"), None);
        assert_eq!(book_tag("lea"), None);
        assert_eq!(book_tag("a/b/9782070548064"), None);
        let voice = "é".repeat(MAX_VOICE);
        assert!(book_tag(&format!("{voice}/9782070548064")).is_some());
        assert_eq!(book_tag(&format!("{voice}e/9782070548064")), None);
    }

    /// A bookmark beyond the last chapter (the book got shorter): read
    /// from the start, not finished at once; the bookmark goes.
    #[tokio::test]
    async fn signet_au_dela_de_la_fin() -> Result<()> {
        use tokio::io::AsyncBufReadExt;
        let (nabd, fake) = fake_nabd().await?;
        let mut sent = tokio::io::BufReader::new(fake).lines();
        let books = book_files(3)?;
        let bookmarks = Bookmarks::Memory(Default::default());
        let mut book = Book {
            voice: "lea".to_owned(),
            isbn: "9782070548064".to_owned(),
            chapter: 0,
            resumed: false,
        };
        bookmarks.write(&book, 5).await;
        let ok = |id: &str| Event::Response {
            request_id: id.to_owned(),
            status: "ok".to_owned(),
        };
        let tag = Event::Rfid {
            app: "nabbookd".to_owned(),
            uid: "d0:02".to_owned(),
            data: Some("lea/9782070548064".to_owned()),
        };
        let mut state = BookState::Idle;
        for event in [tag, ok("mode")] {
            state = book_step(&nabd, state, &event, &mut book, books.path(), &bookmarks).await?;
        }
        let intro = sent_until(&mut sent, "intro").await?;
        assert!(!intro.contains("intro-bookmark"), "{intro}");
        state = book_step(
            &nabd,
            state,
            &ok("intro"),
            &mut book,
            books.path(),
            &bookmarks,
        )
        .await?;
        assert_eq!(state, BookState::Reading);
        sent_until(&mut sent, "lea/1.mp3").await?;
        assert_eq!(bookmarks.read(&book).await, None);
        Ok(())
    }

    /// The bookmarks in their table: none at chapter 1, the chapter after,
    /// by book and voice; forgotten at the end.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: nabweb-rs/test-web.sh"]
    async fn bookmarks_in_postgres() -> Result<()> {
        let db = crate::testdb::scratch_database("nabz_test_signets").await?;
        let bookmarks = Bookmarks::Database(Arc::new(db));
        let mut book = Book {
            voice: "lea".to_owned(),
            isbn: "9782070548064".to_owned(),
            chapter: 1,
            resumed: false,
        };
        bookmarks.save(&book).await;
        assert_eq!(bookmarks.read(&book).await, None);
        book.chapter = 3;
        bookmarks.save(&book).await;
        assert_eq!(bookmarks.load(&book).await, Some(3));
        book.chapter = 4;
        bookmarks.save(&book).await;
        assert_eq!(bookmarks.load(&book).await, Some(4));
        let other_voice = Book {
            voice: "tom".to_owned(),
            isbn: book.isbn.clone(),
            chapter: 0,
            resumed: false,
        };
        assert_eq!(bookmarks.load(&other_voice).await, None);
        // Back to chapter 1 (the button while resuming): no bookmark.
        book.chapter = 1;
        bookmarks.save(&book).await;
        assert_eq!(bookmarks.read(&book).await, None);
        book.chapter = 2;
        bookmarks.save(&book).await;
        bookmarks.forget(&book).await;
        assert_eq!(bookmarks.read(&book).await, None);
        Ok(())
    }

    #[test]
    fn more_voices() {
        let books = tempfile::tempdir().unwrap_or_else(|_| std::process::abort());
        let isbn = books.path().join("9782070548064");
        std::fs::create_dir_all(isbn.join("lea")).unwrap_or_default();
        assert!(!has_more_voices(books.path(), "9782070548064"));
        std::fs::create_dir_all(isbn.join("tom")).unwrap_or_default();
        assert!(has_more_voices(books.path(), "9782070548064"));
    }
}
