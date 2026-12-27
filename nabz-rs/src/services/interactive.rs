//! Interactive services: the Magic 8 Ball and the interactive books
//! (replace the Python daemons nab8balld and nabbookd).
//!
//! While they run, they take the rabbit's events for themselves (nabd's
//! interactive mode). Each one has its own connection to nabd, like in
//! pynab: entering and leaving the interactive mode never changes the
//! subscriptions of the other services.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use serde_json::{Value, json};
use tokio::sync::watch;
use tokio_postgres::Client;

use super::{TAG_LANGS, lang_prefix};
use crate::nabd::{self, Event, Nabd, on_own_connection};
use nabclient::Position;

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
            Event::Response {
                request_id, status, ..
            } if request_id == "set-interactive" => {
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

// ---------- Books read chapter after chapter ----------
//
// The interactive books (ztamps, pynab's nabbookd) and the audio books of
// LibriVox (new in 1.13, src/librivox) are read the same way: a tag (or,
// for LibriVox, the Listen button of its page), an introduction, the
// chapters one after the other from where the book was left, the button to
// close it. The ears go back or forward, as in pynab; in a book of
// LibriVox the gestures too (the recent boards have no accelerometer: the
// ears stay). A book of LibriVox also resumes at the second (nabd-rs says
// where a chapter stopped), announced in the voice of the rabbit once
// prepared, its chapters kept in the cache of nabd-rs.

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
/// How often a reading checks whether the rabbit should sleep (nabd keeps
/// the sleep of the clock waiting while a book is read).
const BEDTIME_EVERY: Duration = Duration::from_secs(60);
/// The application of the tags of the books of LibriVox.
const LIBRIVOX_APP: &str = "nablibrivox";
/// A book of LibriVox resumes this many seconds before where it stopped:
/// the last words heard again.
const RESUME_BACK: u32 = 5;
/// Going back in the first seconds of a chapter goes to the previous one,
/// later to the start of this one (as on a music player).
const FIRST_SECONDS: Duration = Duration::from_secs(10);
/// The gestures of a book of LibriVox, by their names in `gesture_event`:
/// the rabbit tilted to your right as you face it (as the Gestures page of
/// nabweb-rs shows it), the next chapter; to your left, back.
const NEXT_GESTURE: &str = "tilt_left";
const BACK_GESTURE: &str = "tilt_right";

/// Where the books of a reading come from.
pub enum Library {
    /// The interactive books (tags of nabbookd): the folders of
    /// [`BOOKS_DIR`], `<isbn>/<voice>/<chapter>.mp3`.
    Ztamp(PathBuf),
    /// The library of the audio books of LibriVox (tags of nablibrivox):
    /// tables of src/librivox, the chapters at archive.org.
    LibriVox(Arc<Client>),
    /// Fast tests of the reading of LibriVox: (book, its chapters), and the
    /// timer.
    #[cfg(test)]
    Memory {
        shelf: Vec<(i32, Vec<String>)>,
        stops_after_chapter: bool,
    },
}

/// What a tag opens.
enum Opening {
    /// Not a tag of this library.
    Nothing,
    Book(Book),
    /// A tag of this library whose book cannot be read: not (or no longer)
    /// in the library, its chapters not there yet, or the service off.
    Missing,
}

impl Library {
    /// The tags of this library (`rfid/<application>`).
    fn tags(&self) -> &'static str {
        match self {
            Library::Ztamp(_) => "rfid/nabbookd",
            _ => "rfid/nablibrivox",
        }
    }

    /// The events of the interactive mode of a book: the button, the ears,
    /// and for LibriVox the gestures.
    fn events(&self) -> &'static [&'static str] {
        match self {
            Library::Ztamp(_) => &["button", "ears"],
            _ => &["button", "ears", "gesture"],
        }
    }

    async fn open(&self, event: &Event) -> Opening {
        let Event::Rfid { app, data, .. } = event else {
            return Opening::Nothing;
        };
        let librivox = |book: Option<crate::librivox::Readable>, id: i32| match book {
            Some(book) if !book.chapters.is_empty() => Opening::Book(Book::new(Kind::LibriVox {
                id,
                title: book.title,
                chapters: book.chapters,
            })),
            _ => Opening::Missing,
        };
        match self {
            Library::Ztamp(books) if app == "nabbookd" => {
                match data.as_deref().and_then(book_tag) {
                    Some((voice, isbn)) => Opening::Book(Book::new(Kind::Ztamp {
                        voice,
                        isbn,
                        books: books.clone(),
                    })),
                    None => Opening::Nothing,
                }
            }
            Library::LibriVox(db) if app == LIBRIVOX_APP => {
                let Some(id) = nabtags::librivox_book(data.as_deref()) else {
                    return Opening::Missing;
                };
                let book = crate::librivox::readable(db, id)
                    .await
                    .inspect_err(|error| tracing::warn!(%error, "librivox: reading a book"))
                    .unwrap_or_default();
                librivox(book, id)
            }
            #[cfg(test)]
            Library::Memory { shelf, .. } if app == LIBRIVOX_APP => {
                let Some(id) = nabtags::librivox_book(data.as_deref()) else {
                    return Opening::Missing;
                };
                let book = shelf
                    .iter()
                    .find(|(book, _)| *book == id)
                    .map(|(_, chapters)| crate::librivox::Readable {
                        title: format!("Livre {id}"),
                        chapters: chapters.clone(),
                    });
                librivox(book, id)
            }
            _ => Opening::Nothing,
        }
    }

    /// A book asked from the page (the Listen button of LibriVox), as its
    /// tag would ask it.
    async fn asked(&self) -> Option<Event> {
        let Library::LibriVox(db) = self else {
            return None;
        };
        let id = crate::librivox::take_play_request(db)
            .await
            .inspect_err(|error| tracing::warn!(%error, "librivox: Listen button"))
            .ok()??;
        Some(Event::Rfid {
            app: LIBRIVOX_APP.to_owned(),
            uid: String::new(),
            data: Some(id.to_string()),
        })
    }

    /// Whether the reading stops at the end of each chapter (the timer of
    /// LibriVox).
    async fn stops_after_chapter(&self) -> bool {
        match self {
            Library::Ztamp(_) => false,
            Library::LibriVox(db) => crate::librivox::stops_after_chapter(db)
                .await
                .inspect_err(|error| tracing::warn!(%error, "librivox: the timer"))
                .unwrap_or(false),
            #[cfg(test)]
            Library::Memory {
                stops_after_chapter,
                ..
            } => *stops_after_chapter,
        }
    }

    /// The introduction of `book`: the usual one; resumed, the voice of
    /// the rabbit for a book of LibriVox (its title and chapter, once
    /// prepared by the message server), else pynab's sound.
    async fn intro(&self, book: &Book) -> (String, &'static str) {
        if !book.resumed {
            return (INTRO.0.to_owned(), INTRO.1);
        }
        let Kind::LibriVox { title, .. } = &book.kind else {
            return (INTRO_BOOKMARK.0.to_owned(), INTRO_BOOKMARK.1);
        };
        let french = match self {
            Library::LibriVox(db) => crate::db::french(db).await.unwrap_or(true),
            _ => true,
        };
        let chapter = i32::try_from(book.chapter + 1).unwrap_or(i32::MAX);
        let text = crate::librivox::resume_text(title, chapter, french);
        (
            format!(
                "{};{}",
                nabvoices::resource(&text, nabvoices::Tone::Normal),
                INTRO_BOOKMARK.0
            ),
            INTRO_BOOKMARK.1,
        )
    }
}

/// Where a book was left: its chapter (from 1), and the second of that
/// chapter where it resumes (always 0 for an interactive book).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mark {
    chapter: u32,
    seconds: u32,
}

/// Where each book was left (pynab #121). Saved at the start of each
/// chapter, where a chapter of LibriVox stopped, removed at the start of
/// the book and at its end; an interrupted interactive book resumes at the
/// start of its chapter.
pub enum Bookmarks {
    /// Table nabbookd_bookmark (migration 0003_bookmarks of nabweb-rs) for
    /// the interactive books, by book and voice; columns `chapter` and
    /// `chapter_seconds` of nablibrivox_library (migration 0015_librivox)
    /// for LibriVox, whose changes are told to `voices` (the voice of the
    /// resumption to prepare).
    Database {
        db: Arc<Client>,
        voices: Option<Arc<watch::Sender<()>>>,
    },
    /// Fast tests of the reading (the tables have their own tests).
    #[cfg(test)]
    Memory(std::sync::Mutex<std::collections::HashMap<(String, String), Mark>>),
}

impl Bookmarks {
    /// Where to resume, if anywhere.
    async fn load(&self, book: &Book) -> Option<Mark> {
        self.read(book).await.filter(|mark| mark.chapter >= 1)
    }

    /// The book is at its chapter, from `seconds`: kept unless at the very
    /// start of the book.
    async fn save(&self, book: &Book, seconds: u32) {
        match book.mark(seconds) {
            Some(mark) => self.write(book, mark).await,
            None => self.forget(book).await,
        }
    }

    /// The chapter of `book` ended: played to its end, or not played (its
    /// sound out of reach). The page of LibriVox says which one is missing.
    async fn ended(&self, book: &Book, played: bool) {
        if let (Bookmarks::Database { db, .. }, Kind::LibriVox { id, .. }) = (self, &book.kind)
            && let Ok(chapter) = i32::try_from(book.chapter)
            && let Err(error) = crate::librivox::chapter_ended(db, *id, chapter, played).await
        {
            tracing::warn!(error = format!("{error:#}"), "librivox: end of a chapter");
        }
    }

    /// The chapter of `book` stopped at `position` (nabd-rs, PROTOCOL.md):
    /// a book of LibriVox resumes there next time, a little before.
    async fn stopped(&self, book: &Book, position: Option<Position>) {
        if let (Kind::LibriVox { .. }, Some(Position { sound: 0, at })) = (&book.kind, position) {
            let seconds = u32::try_from(at.as_secs()).unwrap_or(u32::MAX);
            self.save(book, seconds.saturating_sub(RESUME_BACK)).await;
        }
    }

    /// A bookmark of LibriVox changed: its voice may have to be prepared.
    fn changed(&self, book: &Book) {
        if let (
            Bookmarks::Database {
                voices: Some(voices),
                ..
            },
            Kind::LibriVox { .. },
        ) = (self, &book.kind)
        {
            voices.send_replace(());
        }
    }

    // ---- The store, without rules.

    async fn read(&self, book: &Book) -> Option<Mark> {
        let mark = |chapter: i32, seconds: i32| {
            Some(Mark {
                chapter: u32::try_from(chapter).ok()?,
                seconds: u32::try_from(seconds).ok()?,
            })
        };
        match (self, &book.kind) {
            (Bookmarks::Database { db, .. }, Kind::Ztamp { voice, isbn, .. }) => {
                let row = db
                    .query_opt(
                        "SELECT chapter FROM nabbookd_bookmark WHERE isbn = $1 AND voice = $2",
                        &[isbn, voice],
                    )
                    .await
                    .inspect_err(|error| tracing::warn!(%error, "books: reading a bookmark"))
                    .ok()??;
                mark(row.try_get(0).ok()?, 0)
            }
            (Bookmarks::Database { db, .. }, Kind::LibriVox { id, .. }) => {
                let (chapter, seconds) = crate::librivox::bookmark(db, *id)
                    .await
                    .inspect_err(|error| tracing::warn!(%error, "librivox: reading a bookmark"))
                    .ok()??;
                mark(chapter, seconds)
            }
            #[cfg(test)]
            (Bookmarks::Memory(marks), _) => marks.lock().ok()?.get(&book.key()).copied(),
        }
    }

    async fn write(&self, book: &Book, mark: Mark) {
        let chapter = i32::try_from(mark.chapter).unwrap_or(i32::MAX);
        let seconds = i32::try_from(mark.seconds).unwrap_or(i32::MAX);
        let saved = match (self, &book.kind) {
            (Bookmarks::Database { db, .. }, Kind::Ztamp { voice, isbn, .. }) => db
                .execute(
                    "INSERT INTO nabbookd_bookmark (isbn, voice, chapter, updated_at) \
                     VALUES ($1, $2, $3, now()) ON CONFLICT (isbn, voice) \
                     DO UPDATE SET chapter = $3, updated_at = now()",
                    &[isbn, voice, &chapter],
                )
                .await
                .map(drop)
                .map_err(anyhow::Error::from),
            (Bookmarks::Database { db, .. }, Kind::LibriVox { id, .. }) => {
                crate::librivox::set_bookmark(db, *id, Some((chapter, seconds))).await
            }
            #[cfg(test)]
            (Bookmarks::Memory(marks), _) => {
                if let Ok(mut marks) = marks.lock() {
                    marks.insert(book.key(), mark);
                }
                Ok(())
            }
        };
        if let Err(error) = saved {
            tracing::warn!(error = format!("{error:#}"), "books: saving a bookmark");
        }
        self.changed(book);
    }

    async fn forget(&self, book: &Book) {
        let forgotten = match (self, &book.kind) {
            (Bookmarks::Database { db, .. }, Kind::Ztamp { voice, isbn, .. }) => db
                .execute(
                    "DELETE FROM nabbookd_bookmark WHERE isbn = $1 AND voice = $2",
                    &[isbn, voice],
                )
                .await
                .map(drop)
                .map_err(anyhow::Error::from),
            (Bookmarks::Database { db, .. }, Kind::LibriVox { id, .. }) => {
                crate::librivox::set_bookmark(db, *id, None).await
            }
            #[cfg(test)]
            (Bookmarks::Memory(marks), _) => {
                if let Ok(mut marks) = marks.lock() {
                    marks.remove(&book.key());
                }
                Ok(())
            }
        };
        if let Err(error) = forgotten {
            tracing::warn!(error = format!("{error:#}"), "books: removing a bookmark");
        }
        self.changed(book);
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
    /// Back by the gesture, once nabd said where the chapter stopped: to
    /// its start, or to the previous one in its first seconds.
    Rewinding,
    /// To another chapter, once nabd stopped this one, then after the
    /// sound of the change: `back` chapters before the next one (0: the
    /// next one, 1: this one again, 2: the previous one).
    Changing {
        back: u32,
    },
    Outro,
}

/// Longest voice of a book (column `voice` of nabbookd_bookmark).
const MAX_VOICE: usize = 64;

/// Which book, and where its chapters are.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Kind {
    /// An interactive book: its voice and ISBN, its chapters in `books`
    /// ([`BOOKS_DIR`]), `<isbn>/<voice>/<chapter>.mp3`.
    Ztamp {
        voice: String,
        isbn: String,
        books: PathBuf,
    },
    /// A book of LibriVox (its number), its title, the sounds of its
    /// chapters in order.
    LibriVox {
        id: i32,
        title: String,
        chapters: Vec<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Book {
    kind: Kind,
    chapter: u32,
    /// Where the next chapter read starts, in seconds (a book resumed).
    at: u32,
    /// Resumed at its bookmark (during the introduction).
    resumed: bool,
}

impl Default for Book {
    /// No book yet: one without chapters (nothing to read).
    fn default() -> Book {
        Book::new(Kind::LibriVox {
            id: 0,
            title: String::new(),
            chapters: Vec::new(),
        })
    }
}

impl Book {
    fn new(kind: Kind) -> Book {
        Book {
            kind,
            chapter: 0,
            at: 0,
            resumed: false,
        }
    }

    /// The sound of chapter `number`, if the book has it.
    fn sound(&self, number: u32) -> Option<String> {
        match &self.kind {
            Kind::Ztamp { voice, isbn, books } => {
                let file = books.join(isbn).join(voice).join(format!("{number}.mp3"));
                file.is_file()
                    .then(|| format!("nabbookd/books/{isbn}/{voice}/{number}.mp3"))
            }
            Kind::LibriVox { chapters, .. } => {
                let index = usize::try_from(number).ok()?.checked_sub(1)?;
                chapters.get(index).cloned()
            }
        }
    }

    /// Its bookmark at its chapter, from `seconds` (an interactive book:
    /// from its start); none at the very start of the book.
    fn mark(&self, seconds: u32) -> Option<Mark> {
        let seconds = match self.kind {
            Kind::Ztamp { .. } => 0,
            Kind::LibriVox { .. } => seconds,
        };
        (self.chapter > 1 || (self.chapter == 1 && seconds > 0)).then_some(Mark {
            chapter: self.chapter,
            seconds,
        })
    }

    /// The command that reads chapter `sound` from `start` seconds, kept,
    /// for LibriVox, in the cache of nabd-rs with the next chapter.
    fn reading(&self, sound: String, start: u32) -> Value {
        let mut item = json!({"audio": [sound]});
        if start > 0 {
            item["start"] = json!(start);
        }
        if let Kind::LibriVox { .. } = self.kind {
            item["cache"] = json!(true);
            if let Some(next) = self.sound(self.chapter + 1) {
                item["preload"] = json!(next);
            }
        }
        json!({"type": "command", "sequence": [item], "request_id": "reading"})
    }

    /// The sound of the end of the book: whether another voice can read it.
    fn outro(&self) -> &'static str {
        match &self.kind {
            Kind::Ztamp { isbn, books, .. } if has_more_voices(books, isbn) => "outro-alt",
            _ => "outro-noalt",
        }
    }

    #[cfg(test)]
    fn key(&self) -> (String, String) {
        match &self.kind {
            Kind::Ztamp { voice, isbn, .. } => (isbn.clone(), voice.clone()),
            Kind::LibriVox { id, .. } => (id.to_string(), LIBRIVOX_APP.to_owned()),
        }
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

/// Next chapter (from [`Book::at`]), or the end of the book; returns the
/// new state.
async fn next_chapter(nabd: &Nabd, book: &mut Book, bookmarks: &Bookmarks) -> Result<BookState> {
    book.chapter += 1;
    let at = std::mem::take(&mut book.at);
    if let Some(sound) = book.sound(book.chapter) {
        nabd.send(&book.reading(sound, at)).await?;
        bookmarks.save(book, at).await;
        return Ok(BookState::Reading);
    }
    // The end of the book: read again from the start next time.
    bookmarks.forget(book).await;
    let outro = book.outro();
    nabd.send(&command(
        &format!("nabbookd/{outro}.mp3"),
        Some(&format!("nabbookd/{outro}.chor")),
        Some("outro"),
    ))
    .await?;
    Ok(BookState::Outro)
}

async fn leave(nabd: &Nabd, library: &Library, abort_sound: bool) -> Result<BookState> {
    if abort_sound {
        nabd.send(&crate::actions::abort_packet(&super::expires_in(1)))
            .await?;
    }
    nabd.set_events(&[library.tags()], "idle").await?;
    Ok(BookState::Idle)
}

/// Closes the book: the chapter being read stopped first (`cut`: the
/// button, the time to sleep), with the sound of the button; else (the
/// timer) at the end of a chapter. Its bookmark is where nabd stopped it.
async fn close(nabd: &Nabd, cut: bool) -> Result<BookState> {
    let mut sequence = vec![json!({
        "audio": ["nabbookd/interrupt.mp3"], "choreography": "nabbookd/interrupt.chor",
    })];
    if cut {
        cancel(nabd, "reading").await?;
        sequence.insert(0, json!({"audio": ["nabd/abort.wav"]}));
    }
    nabd.send(&json!({"type": "command", "sequence": sequence, "request_id": "outro"}))
        .await?;
    Ok(BookState::Outro)
}

async fn cancel(nabd: &Nabd, request_id: &str) -> Result<()> {
    nabd.send(&json!({"type": "cancel", "request_id": request_id}))
        .await
}

/// The sound of a change of chapter: back, or forward.
async fn change_sound(nabd: &Nabd, back: bool) -> Result<()> {
    let sound = if back { "previous" } else { "next" };
    nabd.send(&command(
        &format!("nabbookd/{sound}.mp3"),
        None,
        Some("feedback"),
    ))
    .await
}

/// Next state of the reading after an event.
async fn book_step(
    nabd: &Nabd,
    state: BookState,
    event: &Event,
    book: &mut Book,
    library: &Library,
    bookmarks: &Bookmarks,
) -> Result<BookState> {
    let click = matches!(event, Event::Button(button) if button == "click");
    // The answer of nabd to the packet `id`: ok, canceled, error…
    let answer = |id: &str| match event {
        Event::Response {
            request_id, status, ..
        } if request_id == id => Some(status.as_str()),
        _ => None,
    };
    let response = |id: &str| answer(id) == Some("ok");
    // Where the chapter stopped, if nabd says it.
    let position = match event {
        Event::Response { position, .. } => *position,
        _ => None,
    };
    let gesture = |name: &str| matches!(event, Event::Gesture(gesture) if gesture == name);
    Ok(match state {
        BookState::Idle => match event {
            Event::State(rabbit) if rabbit != "idle" => BookState::Busy,
            _ => match library.open(event).await {
                Opening::Nothing => BookState::Idle,
                // Removed from the library (or the service off): the sound
                // of a request that cannot be done, as for a radio removed.
                Opening::Missing => {
                    nabd.send(&crate::actions::abort_packet(&super::expires_in(1)))
                        .await?;
                    BookState::Idle
                }
                Opening::Book(opened) => {
                    *book = opened;
                    // At its bookmark: the next chapter is the one left. A
                    // chapter no longer there (the book changed): from the
                    // start.
                    if let Some(mark) = bookmarks.load(book).await {
                        if book.sound(mark.chapter).is_some() {
                            book.chapter = mark.chapter - 1;
                            book.at = mark.seconds;
                            book.resumed = true;
                        } else {
                            bookmarks.forget(book).await;
                        }
                    }
                    nabd.send(&json!({
                        "type": "mode", "mode": "interactive", "events": library.events(), "request_id": "mode",
                    }))
                    .await?;
                    BookState::StartingInteractive
                }
            },
        },
        BookState::Busy => match event {
            Event::State(rabbit) if rabbit == "idle" => BookState::Idle,
            _ => BookState::Busy,
        },
        BookState::StartingInteractive if response("mode") => {
            let (intro, choreography) = library.intro(book).await;
            nabd.send(&command(&intro, Some(choreography), Some("intro")))
                .await?;
            BookState::Intro
        }
        // The interactive mode was refused: nothing to read.
        BookState::StartingInteractive if answer("mode").is_some() => BookState::Idle,
        BookState::StartingInteractive if click => leave(nabd, library, true).await?,
        BookState::Intro if response("intro") => {
            book.resumed = false;
            next_chapter(nabd, book, bookmarks).await?
        }
        // The introduction could not be played: closed.
        BookState::Intro if answer("intro").is_some() => leave(nabd, library, true).await?,
        // A click while it announces the resumption: from the start.
        BookState::Intro if click && book.resumed => {
            cancel(nabd, "intro").await?;
            book.chapter = 0;
            book.at = 0;
            book.resumed = false;
            next_chapter(nabd, book, bookmarks).await?
        }
        BookState::Intro if click => {
            cancel(nabd, "intro").await?;
            leave(nabd, library, true).await?
        }
        BookState::Reading => match (answer("reading"), event) {
            // The timer: closed at the end of the chapter, resumed at the
            // start of the next one.
            (Some("ok"), _)
                if book.sound(book.chapter + 1).is_some()
                    && library.stops_after_chapter().await =>
            {
                bookmarks.ended(book, true).await;
                book.chapter += 1;
                bookmarks.save(book, 0).await;
                close(nabd, false).await?
            }
            (Some("ok"), _) => {
                bookmarks.ended(book, true).await;
                next_chapter(nabd, book, bookmarks).await?
            }
            // Stopped by someone else (the Stop button of the page):
            // closed, its bookmark where it stopped.
            (Some("canceled"), _) => {
                bookmarks.stopped(book, position).await;
                leave(nabd, library, false).await?
            }
            // The chapter could not be played (its file out of reach, the
            // Wi-Fi lost too long): closed, its bookmark where it stopped,
            // the page says which one.
            (Some(_), _) => {
                bookmarks.stopped(book, position).await;
                bookmarks.ended(book, false).await;
                leave(nabd, library, true).await?
            }
            _ if click => close(nabd, true).await?,
            (None, Event::Ear(ear)) if ear == "left" => {
                cancel(nabd, "reading").await?;
                BookState::Changing { back: 2 }
            }
            (None, Event::Ear(ear)) if ear == "right" => {
                cancel(nabd, "reading").await?;
                BookState::Changing { back: 0 }
            }
            _ if gesture(NEXT_GESTURE) => {
                cancel(nabd, "reading").await?;
                BookState::Changing { back: 0 }
            }
            _ if gesture(BACK_GESTURE) => {
                cancel(nabd, "reading").await?;
                BookState::Rewinding
            }
            _ => BookState::Reading,
        },
        BookState::Rewinding if answer("reading").is_some() => {
            let back = match position {
                Some(Position { sound: 0, at }) if at >= FIRST_SECONDS => 1,
                _ => 2,
            };
            change_sound(nabd, true).await?;
            BookState::Changing { back }
        }
        BookState::Changing { back } if answer("reading").is_some() => {
            change_sound(nabd, back > 0).await?;
            state
        }
        BookState::Changing { back } if answer("feedback").is_some() => {
            book.chapter = book.chapter.saturating_sub(back);
            next_chapter(nabd, book, bookmarks).await?
        }
        // The chapter closed by the button or the time to sleep: where it
        // stopped.
        BookState::Outro if answer("reading").is_some() => {
            bookmarks.stopped(book, position).await;
            BookState::Outro
        }
        BookState::Outro if response("outro") => leave(nabd, library, false).await?,
        BookState::Outro if click => {
            cancel(nabd, "outro").await?;
            leave(nabd, library, true).await?
        }
        other => other,
    })
}

/// Whether the rabbit should sleep now.
enum Bedtime<'a> {
    /// As the clock says (its schedule, or the sleep asked by hand).
    Clock(&'a Client),
    /// Fast tests: always.
    #[cfg(test)]
    Now,
}

impl Bedtime<'_> {
    async fn now(&self) -> bool {
        match self {
            Bedtime::Clock(db) => super::clock::bedtime(db)
                .await
                .inspect_err(|error| tracing::warn!(%error, "books: reading the sleep"))
                .unwrap_or(false),
            #[cfg(test)]
            Bedtime::Now => true,
        }
    }
}

/// The changes of the cards, for a reading that has some to follow.
async fn reloaded(reload: &mut Option<watch::Receiver<()>>) -> Result<()> {
    match reload {
        Some(reload) => Ok(reload.changed().await?),
        None => std::future::pending().await,
    }
}

/// Reads the books of `library` until nabd goes away. `reload`: the changes
/// of the cards, after which the library may have a book asked from its
/// page; `bedtime`: whether the rabbit should sleep, asked every
/// `bedtime_every` while a chapter is read (then the book is closed).
async fn serve(
    nabd: &Nabd,
    mut events: tokio::sync::broadcast::Receiver<Event>,
    library: &Library,
    bookmarks: &Bookmarks,
    mut reload: Option<watch::Receiver<()>>,
    bedtime: Bedtime<'_>,
    bedtime_every: Duration,
) -> Result<()> {
    let mut state = BookState::Idle;
    let mut book = Book::default();
    let mut bedtime_check = tokio::time::interval(bedtime_every);
    bedtime_check.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        let event = tokio::select! {
            event = nabd::next_event(&mut events) => match event {
                Some(event) => event,
                None => return Ok(()),
            },
            _ = bedtime_check.tick(), if state == BookState::Reading => {
                if bedtime.now().await {
                    tracing::info!("books: closed for the night");
                    state = close(nabd, true).await?;
                }
                continue;
            }
            changed = reloaded(&mut reload) => {
                changed?;
                match library.asked().await {
                    Some(event) => event,
                    None => continue,
                }
            }
        };
        state = book_step(nabd, state, &event, &mut book, library, bookmarks).await?;
    }
}

/// Reads the books of `library` on a connection of its own; `voices`: told
/// when a bookmark of LibriVox changes.
async fn read(
    library: Library,
    db: Arc<Client>,
    reload: Option<watch::Receiver<()>>,
    voices: Option<Arc<watch::Sender<()>>>,
) -> Result<()> {
    let tags = [library.tags()];
    on_own_connection(&tags, |nabd, events| async move {
        let bookmarks = Bookmarks::Database {
            db: Arc::clone(&db),
            voices,
        };
        serve(
            &nabd,
            events,
            &library,
            &bookmarks,
            reload,
            Bedtime::Clock(&db),
            BEDTIME_EVERY,
        )
        .await
    })
    .await
}

/// Put a book's tag on the nose: the rabbit reads it, chapter after
/// chapter, from its bookmark if it was left before the end; the ears go
/// back or forward, the button stops (and, while the resumption is
/// announced, starts again from the beginning).
pub async fn books(db: Arc<Client>) -> Result<()> {
    read(Library::Ztamp(super::data_path(BOOKS_DIR)), db, None, None).await
}

/// The same for the audio books of LibriVox: their tags, and the Listen
/// button of their page (after the reload it asks); the ears and the
/// gestures go back or forward. `voices`: the reload of the voices prepared, told when a book
/// is left at another place (the voice of its resumption).
pub async fn librivox(
    db: Arc<Client>,
    reload: watch::Receiver<()>,
    voices: Arc<watch::Sender<()>>,
) -> Result<()> {
    read(
        Library::LibriVox(Arc::clone(&db)),
        db,
        Some(reload),
        Some(voices),
    )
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
            position: None,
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
            position: None,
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
            position: None,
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

    /// The interactive book of the tests, lea's voice of 9782070548064,
    /// its chapters in `books`.
    fn lea(books: &Path) -> Book {
        Book::new(Kind::Ztamp {
            voice: "lea".to_owned(),
            isbn: "9782070548064".to_owned(),
            books: books.to_owned(),
        })
    }

    /// The bookmark at the start of chapter `number`.
    fn chapter(number: u32) -> Mark {
        Mark {
            chapter: number,
            seconds: 0,
        }
    }

    fn ok(id: &str) -> Event {
        Event::Response {
            request_id: id.to_owned(),
            status: "ok".to_owned(),
            position: None,
        }
    }

    fn tag(app: &str, data: &str) -> Event {
        Event::Rfid {
            app: app.to_owned(),
            uid: "d0:02".to_owned(),
            data: Some(data.to_owned()),
        }
    }

    #[tokio::test]
    async fn livre_mode_refuse_revient_a_idle() -> Result<()> {
        let (nabd, _fake) = fake_nabd().await?;
        let books = tempfile::tempdir()?;
        let library = Library::Ztamp(books.path().to_owned());
        let bookmarks = Bookmarks::Memory(Default::default());
        let mut book = lea(books.path());
        let refused = Event::Response {
            request_id: "mode".to_owned(),
            status: "error".to_owned(),
            position: None,
        };
        let state = book_step(
            &nabd,
            BookState::StartingInteractive,
            &refused,
            &mut book,
            &library,
            &bookmarks,
        )
        .await?;
        assert_eq!(state, BookState::Idle);
        let state = book_step(
            &nabd,
            BookState::StartingInteractive,
            &ok("mode"),
            &mut book,
            &library,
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

    /// Feeds `events` to the reading, from `state`; returns the new state.
    async fn steps(
        nabd: &Nabd,
        mut state: BookState,
        events: &[Event],
        book: &mut Book,
        library: &Library,
        bookmarks: &Bookmarks,
    ) -> Result<BookState> {
        for event in events {
            state = book_step(nabd, state, event, book, library, bookmarks).await?;
        }
        Ok(state)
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
        let library = Library::Ztamp(books.path().to_owned());
        let bookmarks = Bookmarks::Memory(Default::default());
        let mut book = Book::default();
        let tag = tag("nabbookd", "lea/9782070548064");
        let click = Event::Button("click".to_owned());
        // Read chapters 1 and 2, then stopped.
        let events = [
            tag.clone(),
            ok("mode"),
            ok("intro"),
            ok("reading"),
            click,
            ok("outro"),
        ];
        let state = steps(
            &nabd,
            BookState::Idle,
            &events,
            &mut book,
            &library,
            &bookmarks,
        )
        .await?;
        assert_eq!(state, BookState::Idle);
        sent_until(&mut sent, "books/9782070548064/lea/2.mp3").await?;
        // Back: the bookmark introduction, then chapter 2.
        let again = [tag.clone(), ok("mode")];
        let state = steps(&nabd, state, &again, &mut book, &library, &bookmarks).await?;
        assert!(
            sent_until(&mut sent, "intro")
                .await?
                .contains("intro-bookmark.mp3;nabbookd/intro.mp3")
        );
        let state = steps(
            &nabd,
            state,
            &[ok("intro")],
            &mut book,
            &library,
            &bookmarks,
        )
        .await?;
        sent_until(&mut sent, "lea/2.mp3").await?;
        // To the end: the bookmark goes.
        let end = [ok("reading"), ok("reading"), ok("outro")];
        let state = steps(&nabd, state, &end, &mut book, &library, &bookmarks).await?;
        sent_until(&mut sent, "outro-noalt").await?;
        assert_eq!(state, BookState::Idle);
        steps(&nabd, state, &again, &mut book, &library, &bookmarks).await?;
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
        let library = Library::Ztamp(books.path().to_owned());
        let bookmarks = Bookmarks::Memory(Default::default());
        let mut book = lea(books.path());
        bookmarks.write(&book, chapter(3)).await;
        let events = [
            tag("nabbookd", "lea/9782070548064"),
            ok("mode"),
            Event::Button("click".to_owned()),
        ];
        let state = steps(
            &nabd,
            BookState::Idle,
            &events,
            &mut book,
            &library,
            &bookmarks,
        )
        .await?;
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
        let library = Library::Ztamp(books.path().to_owned());
        let bookmarks = Bookmarks::Memory(Default::default());
        let mut book = lea(books.path());
        bookmarks.write(&book, chapter(5)).await;
        let events = [tag("nabbookd", "lea/9782070548064"), ok("mode")];
        let state = steps(
            &nabd,
            BookState::Idle,
            &events,
            &mut book,
            &library,
            &bookmarks,
        )
        .await?;
        let intro = sent_until(&mut sent, "intro").await?;
        assert!(!intro.contains("intro-bookmark"), "{intro}");
        let state = steps(
            &nabd,
            state,
            &[ok("intro")],
            &mut book,
            &library,
            &bookmarks,
        )
        .await?;
        assert_eq!(state, BookState::Reading);
        sent_until(&mut sent, "lea/1.mp3").await?;
        assert_eq!(bookmarks.read(&book).await, None);
        Ok(())
    }

    /// The library of LibriVox of the tests: book 47, three chapters.
    fn shelf() -> Library {
        let chapters = (1..=3)
            .map(|n| format!("https://archive.example/47/{n}.mp3"))
            .collect();
        Library::Memory {
            shelf: vec![(47, chapters)],
            stops_after_chapter: false,
        }
    }

    /// The tag of a book not (or no longer) in the library, or not a book:
    /// the sound of a request that cannot be done, nothing read.
    #[tokio::test]
    async fn livre_audio_absent() -> Result<()> {
        use tokio::io::AsyncBufReadExt;
        let (nabd, fake) = fake_nabd().await?;
        let mut sent = tokio::io::BufReader::new(fake).lines();
        let library = shelf();
        let bookmarks = Bookmarks::Memory(Default::default());
        let mut book = Book::default();
        for data in ["999", "abc", ""] {
            let event = tag(LIBRIVOX_APP, data);
            let state = steps(
                &nabd,
                BookState::Idle,
                &[event],
                &mut book,
                &library,
                &bookmarks,
            )
            .await?;
            assert_eq!(state, BookState::Idle);
            sent_until(&mut sent, "nabd/abort.wav").await?;
        }
        // The tags of the other applications are not for this library.
        let other = tag("nabbookd", "lea/9782070548064");
        let state = steps(
            &nabd,
            BookState::Idle,
            &[other],
            &mut book,
            &library,
            &bookmarks,
        )
        .await?;
        assert_eq!(state, BookState::Idle);
        Ok(())
    }

    /// A book of LibriVox read from its tag, its bookmark kept; a chapter
    /// that cannot be played closes the book at that chapter.
    #[tokio::test]
    async fn livre_audio_chapitre_injoignable() -> Result<()> {
        use tokio::io::AsyncBufReadExt;
        let (nabd, fake) = fake_nabd().await?;
        let mut sent = tokio::io::BufReader::new(fake).lines();
        let library = shelf();
        let bookmarks = Bookmarks::Memory(Default::default());
        let mut book = Book::default();
        let events = [
            tag(LIBRIVOX_APP, "47"),
            ok("mode"),
            ok("intro"),
            ok("reading"),
        ];
        let state = steps(
            &nabd,
            BookState::Idle,
            &events,
            &mut book,
            &library,
            &bookmarks,
        )
        .await?;
        assert_eq!(state, BookState::Reading);
        sent_until(&mut sent, "https://archive.example/47/2.mp3").await?;
        assert_eq!(bookmarks.load(&book).await, Some(chapter(2)));
        let unplayable = Event::Response {
            request_id: "reading".to_owned(),
            status: "error".to_owned(),
            position: None,
        };
        let state = steps(&nabd, state, &[unplayable], &mut book, &library, &bookmarks).await?;
        assert_eq!(state, BookState::Idle);
        sent_until(&mut sent, "nabd/abort.wav").await?;
        sent_until(&mut sent, "rfid/nablibrivox").await?;
        // Next time: from chapter 2.
        let again = [tag(LIBRIVOX_APP, "47"), ok("mode")];
        steps(&nabd, state, &again, &mut book, &library, &bookmarks).await?;
        sent_until(&mut sent, "intro-bookmark").await?;
        Ok(())
    }

    /// Time to sleep while a chapter is read: the book closes as with the
    /// button, its bookmark kept (nabd then puts the rabbit to sleep).
    #[tokio::test]
    async fn livre_audio_ferme_pour_la_nuit() -> Result<()> {
        use tokio::io::AsyncBufReadExt;
        let (nabd, fake) = fake_nabd().await?;
        let mut sent = tokio::io::BufReader::new(fake).lines();
        let library = shelf();
        let bookmarks = Bookmarks::Memory(Default::default());
        let events = nabd.events();
        let reading = serve(
            &nabd,
            events,
            &library,
            &bookmarks,
            None,
            Bedtime::Now,
            Duration::from_millis(10),
        );
        let test = async {
            for event in [tag(LIBRIVOX_APP, "47"), ok("mode"), ok("intro")] {
                nabd.inject(event);
            }
            sent_until(&mut sent, "https://archive.example/47/1.mp3").await?;
            sent_until(&mut sent, "nabbookd/interrupt.mp3").await?;
            Ok::<_, anyhow::Error>(())
        };
        tokio::select! {
            result = reading => result?,
            result = test => result?,
        }
        Ok(())
    }

    /// The answer of nabd-rs to the reading, stopped at `seconds` of its
    /// sound.
    fn stopped_at(status: &str, seconds: u64) -> Event {
        Event::Response {
            request_id: "reading".to_owned(),
            status: status.to_owned(),
            position: Some(Position {
                sound: 0,
                at: Duration::from_secs(seconds),
            }),
        }
    }

    fn gesture(name: &str) -> Event {
        Event::Gesture(name.to_owned())
    }

    /// A book of LibriVox closed by the button at 2:05 of chapter 1: next
    /// time, the voice of the rabbit (its title and chapter, else pynab's
    /// sound), then the chapter from 2:00, kept in the cache with the next
    /// one. The interactive mode asks the ears and the gestures.
    #[tokio::test]
    async fn livre_audio_repris_a_la_seconde() -> Result<()> {
        use tokio::io::AsyncBufReadExt;
        let (nabd, fake) = fake_nabd().await?;
        let mut sent = tokio::io::BufReader::new(fake).lines();
        let library = shelf();
        let bookmarks = Bookmarks::Memory(Default::default());
        let mut book = Book::default();
        let events = [tag(LIBRIVOX_APP, "47"), ok("mode"), ok("intro")];
        let state = steps(
            &nabd,
            BookState::Idle,
            &events,
            &mut book,
            &library,
            &bookmarks,
        )
        .await?;
        let mode = sent_until(&mut sent, "\"interactive\"").await?;
        assert!(mode.contains("gesture") && mode.contains("ears"), "{mode}");
        let reading = sent_until(&mut sent, "47/1.mp3").await?;
        assert!(!reading.contains("start"), "{reading}");
        assert!(reading.contains("\"cache\":true"), "{reading}");
        assert!(
            reading.contains("\"preload\":\"https://archive.example/47/2.mp3\""),
            "{reading}"
        );
        let close = [
            Event::Button("click".to_owned()),
            stopped_at("canceled", 125),
            ok("outro"),
        ];
        let state = steps(&nabd, state, &close, &mut book, &library, &bookmarks).await?;
        assert_eq!(state, BookState::Idle);
        assert_eq!(
            bookmarks.load(&book).await,
            Some(Mark {
                chapter: 1,
                seconds: 120
            })
        );
        let again = [tag(LIBRIVOX_APP, "47"), ok("mode")];
        let state = steps(&nabd, state, &again, &mut book, &library, &bookmarks).await?;
        let voice = nabvoices::resource(
            &crate::librivox::resume_text("Livre 47", 1, true),
            nabvoices::Tone::Normal,
        );
        let intro = sent_until(&mut sent, "\"intro\"").await?;
        assert!(
            intro.contains(&format!("{voice};nabbookd/intro-bookmark.mp3")),
            "{intro}"
        );
        steps(
            &nabd,
            state,
            &[ok("intro")],
            &mut book,
            &library,
            &bookmarks,
        )
        .await?;
        let reading = sent_until(&mut sent, "47/1.mp3").await?;
        assert!(reading.contains("\"start\":120"), "{reading}");
        Ok(())
    }

    /// The Wi-Fi lost too long in the middle of a chapter: closed with the
    /// sound of failure, resumed where it stopped; a nabd that does not say
    /// where (pynab's, or nabd-rs restarted): at the start of the chapter.
    #[tokio::test]
    async fn livre_audio_coupe_garde_l_endroit() -> Result<()> {
        let (nabd, _fake) = fake_nabd().await?;
        let library = shelf();
        let bookmarks = Bookmarks::Memory(Default::default());
        let mut book = Book::default();
        let events = [
            tag(LIBRIVOX_APP, "47"),
            ok("mode"),
            ok("intro"),
            ok("reading"),
            stopped_at("error", 400),
        ];
        let state = steps(
            &nabd,
            BookState::Idle,
            &events,
            &mut book,
            &library,
            &bookmarks,
        )
        .await?;
        assert_eq!(state, BookState::Idle);
        let at = |chapter: u32, seconds: u32| Some(Mark { chapter, seconds });
        assert_eq!(bookmarks.load(&book).await, at(2, 395));
        let silent = Event::Response {
            request_id: "reading".to_owned(),
            status: "canceled".to_owned(),
            position: None,
        };
        let events = [tag(LIBRIVOX_APP, "47"), ok("mode"), ok("intro"), silent];
        steps(&nabd, state, &events, &mut book, &library, &bookmarks).await?;
        assert_eq!(bookmarks.load(&book).await, at(2, 395));
        Ok(())
    }

    /// The gestures of a book of LibriVox: tilted to your right, the next
    /// chapter; to your left, the start of the chapter, or the previous one
    /// in its first seconds. The ears too, as for an interactive book: the
    /// right one, the next chapter; the left one, the previous one.
    #[tokio::test]
    async fn livre_audio_gestes_et_oreilles() -> Result<()> {
        use tokio::io::AsyncBufReadExt;
        let (nabd, fake) = fake_nabd().await?;
        let mut sent = tokio::io::BufReader::new(fake).lines();
        let library = shelf();
        let bookmarks = Bookmarks::Memory(Default::default());
        let mut book = Book::default();
        let events = [tag(LIBRIVOX_APP, "47"), ok("mode"), ok("intro")];
        let state = steps(
            &nabd,
            BookState::Idle,
            &events,
            &mut book,
            &library,
            &bookmarks,
        )
        .await?;
        let next = [gesture(NEXT_GESTURE), stopped_at("canceled", 30)];
        let state = steps(&nabd, state, &next, &mut book, &library, &bookmarks).await?;
        assert_eq!(state, BookState::Changing { back: 0 });
        sent_until(&mut sent, "nabbookd/next.mp3").await?;
        let state = steps(
            &nabd,
            state,
            &[ok("feedback")],
            &mut book,
            &library,
            &bookmarks,
        )
        .await?;
        assert_eq!((state, book.chapter), (BookState::Reading, 2));
        // 30 s in: back to the start of chapter 2.
        let back = [
            gesture(BACK_GESTURE),
            stopped_at("canceled", 30),
            ok("feedback"),
        ];
        let state = steps(&nabd, state, &back, &mut book, &library, &bookmarks).await?;
        sent_until(&mut sent, "nabbookd/previous.mp3").await?;
        let reading = sent_until(&mut sent, "47/2.mp3").await?;
        assert!(!reading.contains("start"), "{reading}");
        assert_eq!((state, book.chapter), (BookState::Reading, 2));
        // 3 s in: chapter 1.
        let back = [
            gesture(BACK_GESTURE),
            stopped_at("canceled", 3),
            ok("feedback"),
        ];
        let state = steps(&nabd, state, &back, &mut book, &library, &bookmarks).await?;
        assert_eq!((state, book.chapter), (BookState::Reading, 1));
        // The other gestures do nothing.
        let same = steps(
            &nabd,
            state,
            &[gesture("tap")],
            &mut book,
            &library,
            &bookmarks,
        )
        .await?;
        assert_eq!(same, BookState::Reading);
        // The ears, without an accelerometer: chapter 2, then 1 again.
        let right = [
            Event::Ear("right".to_owned()),
            stopped_at("canceled", 30),
            ok("feedback"),
        ];
        let state = steps(&nabd, state, &right, &mut book, &library, &bookmarks).await?;
        assert_eq!((state, book.chapter), (BookState::Reading, 2));
        let left = [
            Event::Ear("left".to_owned()),
            stopped_at("canceled", 30),
            ok("feedback"),
        ];
        let state = steps(&nabd, state, &left, &mut book, &library, &bookmarks).await?;
        assert_eq!((state, book.chapter), (BookState::Reading, 1));
        assert_eq!(library.events(), ["button", "ears", "gesture"]);
        Ok(())
    }

    /// The timer: the rabbit stops at the end of each chapter, the book
    /// left at the start of the next one; at the end of the book, its
    /// usual end.
    #[tokio::test]
    async fn livre_audio_minuterie() -> Result<()> {
        use tokio::io::AsyncBufReadExt;
        let (nabd, fake) = fake_nabd().await?;
        let mut sent = tokio::io::BufReader::new(fake).lines();
        let Library::Memory { shelf, .. } = shelf() else {
            anyhow::bail!("not a shelf");
        };
        let library = Library::Memory {
            shelf,
            stops_after_chapter: true,
        };
        let bookmarks = Bookmarks::Memory(Default::default());
        let mut book = Book::default();
        let events = [
            tag(LIBRIVOX_APP, "47"),
            ok("mode"),
            ok("intro"),
            ok("reading"),
        ];
        let state = steps(
            &nabd,
            BookState::Idle,
            &events,
            &mut book,
            &library,
            &bookmarks,
        )
        .await?;
        assert_eq!(state, BookState::Outro);
        let outro = sent_until(&mut sent, "\"outro\"").await?;
        assert!(
            outro.contains("interrupt.mp3") && !outro.contains("abort"),
            "{outro}"
        );
        assert_eq!(bookmarks.load(&book).await, Some(chapter(2)));
        let state = steps(
            &nabd,
            state,
            &[ok("outro")],
            &mut book,
            &library,
            &bookmarks,
        )
        .await?;
        assert_eq!(state, BookState::Idle);
        // The last chapter: the end of the book.
        bookmarks.write(&book, chapter(3)).await;
        let events = [
            tag(LIBRIVOX_APP, "47"),
            ok("mode"),
            ok("intro"),
            ok("reading"),
        ];
        steps(&nabd, state, &events, &mut book, &library, &bookmarks).await?;
        sent_until(&mut sent, "outro-noalt").await?;
        assert_eq!(bookmarks.load(&book).await, None);
        Ok(())
    }

    /// The bookmarks in their table: none at chapter 1, the chapter after,
    /// by book and voice; forgotten at the end.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: nabweb-rs/test-web.sh"]
    async fn bookmarks_in_postgres() -> Result<()> {
        let db = crate::testdb::scratch_database("nabz_test_signets").await?;
        let bookmarks = Bookmarks::Database {
            db: Arc::new(db),
            voices: None,
        };
        let books = tempfile::tempdir()?;
        let mut book = lea(books.path());
        book.chapter = 1;
        bookmarks.save(&book, 0).await;
        assert_eq!(bookmarks.read(&book).await, None);
        book.chapter = 3;
        bookmarks.save(&book, 0).await;
        assert_eq!(bookmarks.load(&book).await, Some(chapter(3)));
        book.chapter = 4;
        bookmarks.save(&book, 0).await;
        assert_eq!(bookmarks.load(&book).await, Some(chapter(4)));
        let other_voice = Book::new(Kind::Ztamp {
            voice: "tom".to_owned(),
            isbn: "9782070548064".to_owned(),
            books: books.path().to_owned(),
        });
        assert_eq!(bookmarks.load(&other_voice).await, None);
        // Back to chapter 1 (the button while resuming): no bookmark.
        book.chapter = 1;
        bookmarks.save(&book, 0).await;
        assert_eq!(bookmarks.read(&book).await, None);
        book.chapter = 2;
        bookmarks.save(&book, 0).await;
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
