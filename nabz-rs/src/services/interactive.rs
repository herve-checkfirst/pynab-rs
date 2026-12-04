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
                    nabd.listen(subscriptions, "idle-button").await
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

/// Audio books, under PYNAB_DIR.
const BOOKS_DIR: &str = "nabbookd/sounds/nabbookd/books";

/// Book of a tag: (voice, ISBN), as written by the card ("voice/isbn").
pub fn book_tag(data: &str) -> Option<(String, String)> {
    let (voice, isbn) = data.split_once('/')?;
    let isbn_ok =
        (isbn.len() == 10 || isbn.len() == 13) && isbn.bytes().all(|b| b.is_ascii_digit());
    let voice_ok = !voice.is_empty() && !voice.contains('/') && !voice.starts_with('.');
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

struct Book {
    voice: String,
    isbn: String,
    chapter: u32,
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
async fn next_chapter(nabd: &Nabd, book: &mut Book, books: &Path) -> Result<BookState> {
    book.chapter += 1;
    let relative = format!(
        "nabbookd/books/{}/{}/{}.mp3",
        book.isbn, book.voice, book.chapter
    );
    if books
        .join(&book.isbn)
        .join(&book.voice)
        .join(format!("{}.mp3", book.chapter))
        .is_file()
    {
        nabd.send(&command(&relative, None, Some("reading")))
            .await?;
        return Ok(BookState::Reading);
    }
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
        nabd.send(&command("nabd/abort.wav", None, None)).await?;
    }
    nabd.listen(&["rfid/nabbookd"], "idle").await?;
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
                    };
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
            nabd.send(&command(
                "nabbookd/intro.mp3",
                Some("nabbookd/intro.chor"),
                Some("intro"),
            ))
            .await?;
            BookState::Intro
        }
        // The interactive mode was refused: nothing to read.
        BookState::StartingInteractive if matches!(event, Event::Response { request_id, .. } if request_id == "mode") => {
            BookState::Idle
        }
        BookState::StartingInteractive if click => leave(nabd, true).await?,
        BookState::Intro if response("intro") => next_chapter(nabd, book, books).await?,
        BookState::Intro if click => {
            cancel(nabd, "intro").await?;
            leave(nabd, true).await?
        }
        BookState::Reading if response("reading") => next_chapter(nabd, book, books).await?,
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
                next_chapter(nabd, book, books).await?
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
/// chapter; the ears go back or forward, the button stops.
pub async fn books() -> Result<()> {
    on_own_connection(&["rfid/nabbookd"], |nabd, mut events| async move {
        let books = &super::pynab_path(BOOKS_DIR);
        let mut state = BookState::Idle;
        let mut book = Book {
            voice: String::new(),
            isbn: String::new(),
            chapter: 0,
        };
        while let Some(event) = nabd::next_event(&mut events).await {
            state = book_step(&nabd, state, &event, &mut book, books).await?;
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
        let mut book = Book {
            voice: "lea".to_owned(),
            isbn: "9782070548064".to_owned(),
            chapter: 0,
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
        )
        .await?;
        assert_eq!(state, BookState::Intro);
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
