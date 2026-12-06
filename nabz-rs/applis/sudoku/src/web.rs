//! The page of the game and its API, under `/applis/sudoku/` (nginx serves
//! that path from the socket of `nabz-appli-sudoku.socket`, once nabweb-rs
//! said the request carries a session).
//!
//! - `GET /applis/sudoku/`: the page, in the language of the rabbit (header
//!   `X-Nabz-Locale` set by nginx), and its files (`app.js`, `style.css`,
//!   the font), embedded in the program.
//! - `GET api/game`: the game ([`View`]).
//! - `POST api/cell` `{"cell": 0-80, "digit": 0-9}` (0 empties),
//!   `api/note` `{"cell", "digit": 1-9}`, `api/hint` `{}`,
//!   `api/new` `{"level": "easy"|"medium"|"hard"}`: the game after the move.
//! - `GET api/events`: the game again at each change (server-sent events),
//!   a hint of the rabbit's button included; at most [`MAX_STREAMS`] at
//!   once, each for [`STREAM_LIFETIME`] at most (an event `renew` tells the
//!   page to open a new one, which goes through nginx's check of the
//!   session again).
//!
//! The changes come from the rabbit's page only: JSON bodies (a form of
//! another site cannot send one without a CORS preflight, which is never
//! allowed), and an `Origin`, when the browser sends one, that is the
//! address of the rabbit. The session cookie of nabweb-rs is
//! `SameSite=Strict`.

use std::convert::Infallible;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use axum::Router;
use axum::extract::{DefaultBodyLimit, Request, State};
use axum::http::header::{
    CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE, HOST, ORIGIN, REFERRER_POLICY,
    X_CONTENT_TYPE_OPTIONS, X_FRAME_OPTIONS,
};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode};
use axum::middleware::Next;
use axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, watch};

use crate::game::{Game, Notes, Outcome, Refusal, Saves};
use crate::grid::{self, Cell, Grid, Level};
use crate::rabbit::Rabbit;

/// The path of the application: nginx passes the address as it is.
pub const PREFIX: &str = "/applis/sudoku";
/// The locale of the rabbit, set by nginx from the answer of nabweb-rs.
const LOCALE_HEADER: &str = "x-nabz-locale";
/// No body of the API is larger.
const BODY_LIMIT: usize = 1024;
/// Event streams open at once, at most (a few pages, on a few devices).
pub const MAX_STREAMS: usize = 8;
/// An event stream ends after this long; the page opens a new one.
pub const STREAM_LIFETIME: Duration = Duration::from_secs(30 * 60);
/// The page and its files, in the program.
const INDEX: &str = include_str!("../static/index.html");
const SCRIPT: &str = include_str!("../static/app.js");
const STYLE: &str = include_str!("../static/style.css");
const FONT: &[u8] = include_bytes!("../static/dmsans-latin-002a94d0.woff2");
const ICON: &str = include_str!("../static/lapin.svg");
/// Everything comes from the rabbit: nothing external, no inline script.
const POLICY: &str = "default-src 'self'; img-src 'self' data:; style-src 'self'; \
    script-src 'self'; connect-src 'self'; font-src 'self'; frame-ancestors 'none'; \
    base-uri 'none'; form-action 'none'";

/// The state shared by the requests and the rabbit.
pub struct Shared {
    game: Mutex<Game>,
    saves: Saves,
    pub rabbit: Rabbit,
    /// Drawn at each start of the program: the page takes any game of
    /// another instance, whatever its version.
    instance: u32,
    /// Version of the game, increased at each change (from 0 at each
    /// start): the event streams wait on it.
    changes: watch::Sender<u64>,
    /// True once the program stops: the event streams end (the server
    /// waits for the open connections before it stops).
    closing: watch::Sender<bool>,
    /// One permit per event stream open.
    streams: Arc<Semaphore>,
    /// How long an event stream lasts ([`STREAM_LIFETIME`]; shorter in the
    /// tests).
    stream_lifetime: Duration,
    pub activity: Activity,
}

/// Seconds since 1970, for the clock of the game.
pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_secs()).unwrap_or(i64::MAX)
        })
}

impl Shared {
    pub fn new(game: Game, saves: Saves, rabbit: Rabbit) -> Shared {
        Shared {
            game: Mutex::new(game),
            saves,
            rabbit,
            instance: fastrand::u32(..),
            changes: watch::Sender::new(0),
            closing: watch::Sender::new(false),
            streams: Arc::new(Semaphore::new(MAX_STREAMS)),
            stream_lifetime: STREAM_LIFETIME,
            activity: Activity::default(),
        }
    }

    /// Ends the event streams: the program stops.
    pub fn close(&self) {
        self.closing.send_replace(true);
    }

    /// The saving task writes what is left, then ends.
    pub fn finish_saving(&self) {
        self.saves.finish();
    }

    fn game(&self) -> MutexGuard<'_, Game> {
        self.game.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The progress shown by the rabbit: none once won.
    fn progress_of(game: &Game) -> Option<f64> {
        (!game.won).then(|| game.progress())
    }

    /// Tells the rabbit the progress of the current game (at each new
    /// connection to nabd).
    pub fn show_progress(&self) {
        let progress = Self::progress_of(&self.game());
        self.rabbit.show_progress(progress);
    }

    /// Hands the game to the saving task (JSON made under its lock).
    fn queue_save_of(&self, game: &Game) {
        match serde_json::to_vec(game) {
            Ok(bytes) => self.saves.queue(bytes),
            Err(error) => tracing::error!("saving the game: {error}"),
        }
    }

    /// Saves the game as it is (a new game at the first start).
    pub fn queue_save(&self) {
        self.queue_save_of(&self.game());
    }

    /// Applies `change` to the game. If the game changed: a move for the
    /// clock, then saved, told to the pages, and to the rabbit's LEDs if
    /// the progress changed; a refused move changes nothing.
    fn change<T>(&self, change: impl FnOnce(&mut Game) -> T) -> T {
        let (result, progress) = {
            let mut game = self.game();
            let before = game.clone();
            let result = change(&mut game);
            if *game == before {
                return result;
            }
            game.tick(now());
            self.queue_save_of(&game);
            let progress = Self::progress_of(&game);
            let changed = progress != Self::progress_of(&before);
            (result, changed.then_some(progress))
        };
        self.changes.send_modify(|version| *version += 1);
        if let Some(progress) = progress {
            self.rabbit.show_progress(progress);
        }
        result
    }

    /// A move of the page, and what the rabbit does of it.
    fn play(
        &self,
        change: impl FnOnce(&mut Game) -> Result<Outcome, Refusal>,
    ) -> Result<(), Refusal> {
        let outcome = self.change(change)?;
        if outcome.won {
            self.rabbit.victory();
        } else if outcome.conflict {
            self.rabbit.mistake();
        }
        Ok(())
    }

    /// A hint of the page.
    pub fn hint(&self) {
        let mut rng = fastrand::Rng::new();
        let hint = self.change(|game| game.hint(&mut rng));
        if hint.is_some_and(|hint| hint.won) {
            self.rabbit.victory();
        }
    }

    /// A click of the rabbit's button: a hint, if a page of the game is
    /// open (someone is playing) and the rabbit is idle (a click that
    /// wakes it, or during another service's turn, is not for the game).
    pub fn button_hint(&self) {
        if !self.watched() {
            tracing::debug!("click: no page open, no hint");
        } else if !self.rabbit.is_idle() {
            tracing::debug!("click: the rabbit is not idle, no hint");
        } else {
            self.hint();
        }
    }

    /// A page follows the game: an event stream is open.
    fn watched(&self) -> bool {
        self.streams.available_permits() < MAX_STREAMS
    }

    /// A new game; the drawing runs off the runtime (well under a second
    /// on a Pi Zero, even for a hard grid).
    async fn new_game(&self, level: Level) {
        let mut rng = fastrand::Rng::new();
        let drawn = tokio::task::spawn_blocking(move || grid::generate(level, &mut rng)).await;
        match drawn {
            Ok(puzzle) => self.change(|game| *game = Game::new(level, puzzle, now())),
            Err(error) => tracing::error!("drawing a grid: {error}"),
        }
    }

    fn view(&self) -> View {
        let game = self.game();
        let now = now();
        View {
            instance: self.instance,
            version: *self.changes.borrow(),
            level: game.level,
            clues: game.clues,
            entries: game.entries,
            notes: game.notes.clone(),
            conflicts: game.shown().conflicts(),
            revealed: game.revealed.clone(),
            won: game.won,
            elapsed: game.elapsed(now),
            clock_stops_in: game.clock_stops_in(now),
            progress: game.progress(),
            rabbit: *self.rabbit.connected().borrow(),
        }
    }
}

/// The game as the page shows it.
#[derive(Debug, Serialize)]
pub struct View {
    /// The program that answers (see [`Shared::instance`]).
    instance: u32,
    /// Version of the game in this instance: the page keeps the newest.
    version: u64,
    level: Level,
    clues: Grid,
    entries: Grid,
    notes: Notes,
    conflicts: Vec<usize>,
    revealed: Vec<Cell>,
    won: bool,
    /// Seconds played.
    elapsed: u64,
    /// Seconds the clock runs without a move, at most (0: stopped).
    clock_stops_in: u64,
    progress: f64,
    /// nabd is connected: the rabbit plays along.
    rabbit: bool,
}

/// The time of the last request of the page: the program stops once idle
/// long enough (`main.rs`). The event streams do not count: a page left
/// open does not keep the program running. A request in progress needs no
/// count: none lasts anywhere near the idle limit, and the server waits for
/// those in progress before it stops.
#[derive(Debug)]
pub struct Activity {
    last: Mutex<Instant>,
}

impl Default for Activity {
    fn default() -> Self {
        Activity {
            last: Mutex::new(Instant::now()),
        }
    }
}

impl Activity {
    fn touch(&self) {
        *self.last.lock().unwrap_or_else(PoisonError::into_inner) = Instant::now();
    }

    /// Time since the last request began or ended.
    pub fn idle_for(&self) -> Duration {
        self.last
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .elapsed()
    }
}

pub fn router(shared: Arc<Shared>) -> Router {
    let path = |rest: &str| format!("{PREFIX}/{rest}");
    Router::new()
        .route(&path(""), get(index))
        .route(
            &path("app.js"),
            get(|| async { file("text/javascript; charset=utf-8", SCRIPT) }),
        )
        .route(
            &path("style.css"),
            get(|| async { file("text/css; charset=utf-8", STYLE) }),
        )
        .route(
            &path("lapin.svg"),
            get(|| async { file("image/svg+xml", ICON) }),
        )
        .route(&path("dmsans-latin-002a94d0.woff2"), get(font))
        .route(&path("api/game"), get(game))
        .route(&path("api/cell"), post(cell))
        .route(&path("api/note"), post(note))
        .route(&path("api/hint"), post(hint))
        .route(&path("api/new"), post(new_game))
        .route(&path("api/events"), get(events))
        .layer(DefaultBodyLimit::max(BODY_LIMIT))
        .layer(axum::middleware::from_fn_with_state(
            Arc::clone(&shared),
            guard,
        ))
        .with_state(shared)
}

/// Every request: activity, origin of the changes, security headers.
async fn guard(State(shared): State<Arc<Shared>>, request: Request, next: Next) -> Response {
    let counted = !request.uri().path().ends_with("/api/events");
    if counted {
        shared.activity.touch();
    }
    let mut response = if request.method() != Method::GET && !same_origin(request.headers()) {
        error(StatusCode::FORBIDDEN, "Origin checking failed.")
    } else {
        next.run(request).await
    };
    if counted {
        shared.activity.touch();
    }
    let headers = response.headers_mut();
    headers.insert(CONTENT_SECURITY_POLICY, HeaderValue::from_static(POLICY));
    headers.insert(X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(REFERRER_POLICY, HeaderValue::from_static("same-origin"));
    response
}

/// A change comes from a page of the rabbit: its Origin, when the browser
/// sends one, is the address of the rabbit (as nabweb-rs).
fn same_origin(headers: &HeaderMap) -> bool {
    let Some(origin) = headers.get(ORIGIN) else {
        return true;
    };
    let host = headers.get(HOST).and_then(|host| host.to_str().ok());
    match (origin.to_str().ok(), host) {
        (Some(origin), Some(host)) => {
            origin.strip_prefix("http://") == Some(host)
                || origin.strip_prefix("https://") == Some(host)
        }
        _ => false,
    }
}

fn error(status: StatusCode, message: &str) -> Response {
    (
        status,
        axum::Json(json!({"status": "error", "message": message})),
    )
        .into_response()
}

fn file(content_type: &'static str, body: &'static str) -> Response {
    (
        [
            (CONTENT_TYPE, content_type),
            // Checked again at each load: the program may have been updated.
            (CACHE_CONTROL, "no-cache"),
        ],
        body,
    )
        .into_response()
}

async fn font() -> Response {
    (
        [
            (CONTENT_TYPE, "font/woff2"),
            // Its name carries its digest.
            (CACHE_CONTROL, "public, max-age=31536000, immutable"),
        ],
        FONT,
    )
        .into_response()
}

/// The language of the page: French for a French rabbit (and without the
/// header, as nabweb-rs's default), English otherwise.
pub fn language(headers: &HeaderMap) -> &'static str {
    match headers
        .get(LOCALE_HEADER)
        .and_then(|locale| locale.to_str().ok())
    {
        None => "fr",
        Some(locale) if locale.starts_with("fr") => "fr",
        Some(_) => "en",
    }
}

async fn index(headers: HeaderMap) -> Response {
    let page = INDEX.replace("__LANG__", language(&headers));
    ([(CACHE_CONTROL, "no-cache")], Html(page)).into_response()
}

/// A JSON body; anything else answers 4xx in JSON.
struct JsonBody<T>(T);

impl<S: Send + Sync, T: serde::de::DeserializeOwned> axum::extract::FromRequest<S> for JsonBody<T> {
    type Rejection = Response;

    async fn from_request(request: Request, state: &S) -> Result<Self, Self::Rejection> {
        match axum::Json::<T>::from_request(request, state).await {
            Ok(axum::Json(value)) => Ok(JsonBody(value)),
            Err(rejection) => Err(error(rejection.status(), &rejection.body_text())),
        }
    }
}

fn answer(shared: &Shared, result: Result<(), Refusal>) -> Response {
    match result {
        Ok(()) => axum::Json(shared.view()).into_response(),
        Err(Refusal::Invalid) => error(StatusCode::BAD_REQUEST, "Invalid move."),
        Err(Refusal::Fixed) => error(StatusCode::CONFLICT, "This cell cannot change."),
        Err(Refusal::Finished) => error(StatusCode::CONFLICT, "The game is over."),
    }
}

async fn game(State(shared): State<Arc<Shared>>) -> Response {
    axum::Json(shared.view()).into_response()
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Move {
    cell: Cell,
    digit: u8,
}

async fn cell(State(shared): State<Arc<Shared>>, JsonBody(play): JsonBody<Move>) -> Response {
    let result = shared.play(|game| game.place(play.cell, play.digit));
    answer(&shared, result)
}

async fn note(State(shared): State<Arc<Shared>>, JsonBody(play): JsonBody<Move>) -> Response {
    let result = shared.change(|game| game.toggle_note(play.cell, play.digit));
    answer(&shared, result)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

async fn hint(State(shared): State<Arc<Shared>>, JsonBody(Empty {}): JsonBody<Empty>) -> Response {
    shared.hint();
    answer(&shared, Ok(()))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct NewGame {
    level: Level,
}

async fn new_game(
    State(shared): State<Arc<Shared>>,
    JsonBody(NewGame { level }): JsonBody<NewGame>,
) -> Response {
    shared.new_game(level).await;
    answer(&shared, Ok(()))
}

/// An event stream: what it waits for, until when.
struct Stream {
    shared: Arc<Shared>,
    changes: watch::Receiver<u64>,
    connected: watch::Receiver<bool>,
    closing: watch::Receiver<bool>,
    /// Its place among the [`MAX_STREAMS`], given back when it ends.
    _permit: OwnedSemaphorePermit,
    deadline: tokio::time::Instant,
    /// The game sent once.
    started: bool,
    /// `renew` sent: nothing more.
    ended: bool,
}

/// The game at once, then at each change of the game or of the connection
/// to the rabbit, until the program stops or the stream is old enough (an
/// event `renew`, then the end). 503 beyond [`MAX_STREAMS`] streams.
async fn events(State(shared): State<Arc<Shared>>) -> Response {
    let Ok(permit) = Arc::clone(&shared.streams).try_acquire_owned() else {
        return error(StatusCode::SERVICE_UNAVAILABLE, "Too many pages open.");
    };
    let stream = Stream {
        changes: shared.changes.subscribe(),
        connected: shared.rabbit.connected(),
        closing: shared.closing.subscribe(),
        _permit: permit,
        deadline: tokio::time::Instant::now() + shared.stream_lifetime,
        started: false,
        ended: false,
        shared,
    };
    let events = futures_util::stream::unfold(stream, |mut stream| async move {
        if stream.ended || *stream.closing.borrow_and_update() {
            return None;
        }
        if stream.started {
            tokio::select! {
                changed = stream.changes.changed() => changed.ok()?,
                changed = stream.connected.changed() => changed.ok()?,
                _ = stream.closing.changed() => return None,
                () = tokio::time::sleep_until(stream.deadline) => {
                    stream.ended = true;
                    let renew = SseEvent::default().event("renew").data("");
                    return Some((Ok::<_, Infallible>(renew), stream));
                }
            }
        }
        stream.started = true;
        let data = serde_json::to_string(&stream.shared.view()).ok()?;
        let event = SseEvent::default().event("game").data(data);
        Some((Ok(event), stream))
    });
    Sse::new(events)
        .keep_alive(KeepAlive::default())
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::tests::{CLUES, SOLUTION, game as test_game};
    use crate::game::{STATE_FILE, Store};
    use axum::body::Body;
    use http_body_util::BodyExt;
    use serde_json::Value;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::net::TcpListener;
    use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
    use tower::ServiceExt;

    const WAIT: Duration = Duration::from_secs(5);

    struct Test {
        shared: Arc<Shared>,
        directory: tempfile::TempDir,
    }

    /// An address where nobody listens.
    async fn nowhere() -> anyhow::Result<String> {
        Ok(TcpListener::bind("127.0.0.1:0")
            .await?
            .local_addr()?
            .to_string())
    }

    impl Test {
        /// The test game, and a rabbit that never connects.
        async fn new() -> anyhow::Result<Test> {
            Test::with(&nowhere().await?, STREAM_LIFETIME, tempfile::tempdir()?)
        }

        /// The test game, kept in `directory`, the rabbit at `nabd`.
        fn with(
            nabd: &str,
            stream_lifetime: Duration,
            directory: tempfile::TempDir,
        ) -> anyhow::Result<Test> {
            let (saves, saving) = Saves::new(Store::new(directory.path()));
            tokio::spawn(saving);
            let (rabbit, _events) = Rabbit::connect(nabd);
            let mut shared = Shared::new(test_game(), saves, rabbit);
            shared.stream_lifetime = stream_lifetime;
            Ok(Test {
                shared: Arc::new(shared),
                directory,
            })
        }

        async fn send(&self, request: Request) -> anyhow::Result<Response> {
            Ok(router(Arc::clone(&self.shared)).oneshot(request).await?)
        }

        async fn get(&self, path: &str) -> anyhow::Result<Response> {
            self.send(Request::get(format!("{PREFIX}/{path}")).body(Body::empty())?)
                .await
        }

        async fn post(&self, path: &str, body: &str) -> anyhow::Result<Response> {
            let request = Request::post(format!("{PREFIX}/{path}"))
                .header(HOST, "lapin.local")
                .header(ORIGIN, "http://lapin.local")
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_owned()))?;
            self.send(request).await
        }

        fn version(&self) -> u64 {
            *self.shared.changes.borrow()
        }

        /// Waits until the saved game passes `check`.
        async fn saved(&self, check: impl Fn(&Game) -> bool) -> anyhow::Result<()> {
            let store = Store::new(self.directory.path());
            tokio::time::timeout(WAIT, async {
                while !store.load().is_some_and(|game| check(&game)) {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            })
            .await?;
            Ok(())
        }
    }

    /// A fake nabd, connected to the game.
    struct FakeNabd {
        lines: tokio::io::Lines<BufReader<OwnedReadHalf>>,
        writer: OwnedWriteHalf,
    }

    impl FakeNabd {
        /// The game connected to a fake nabd, the button subscribed.
        async fn with_game(stream_lifetime: Duration) -> anyhow::Result<(Test, FakeNabd)> {
            let listener = TcpListener::bind("127.0.0.1:0").await?;
            let address = listener.local_addr()?.to_string();
            let test = Test::with(&address, stream_lifetime, tempfile::tempdir()?)?;
            let (stream, _) = tokio::time::timeout(WAIT, listener.accept()).await??;
            let (reader, writer) = stream.into_split();
            let mut nabd = FakeNabd {
                lines: BufReader::new(reader).lines(),
                writer,
            };
            assert_eq!(
                nabd.packet().await?,
                json!({"type": "mode", "mode": "idle", "events": ["button"]})
            );
            let mut connected = test.shared.rabbit.connected();
            tokio::time::timeout(WAIT, connected.wait_for(|connected| *connected)).await??;
            Ok((test, nabd))
        }

        async fn packet(&mut self) -> anyhow::Result<Value> {
            let line = tokio::time::timeout(WAIT, self.lines.next_line())
                .await??
                .ok_or_else(|| anyhow::anyhow!("connection closed"))?;
            Ok(serde_json::from_str(&line)?)
        }

        /// Tells the state of the rabbit, and waits until the game knows it.
        async fn state(&mut self, state: &str, test: &Test) -> anyhow::Result<()> {
            let packet = json!({"type": "state", "state": state}).to_string();
            self.writer
                .write_all(format!("{packet}\r\n").as_bytes())
                .await?;
            tokio::time::timeout(WAIT, async {
                while test.shared.rabbit.is_idle() != (state == "idle") {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await?;
            Ok(())
        }
    }

    async fn json(response: Response) -> anyhow::Result<Value> {
        let bytes = response.into_body().collect().await?.to_bytes();
        Ok(serde_json::from_slice(&bytes)?)
    }

    async fn text(response: Response) -> anyhow::Result<String> {
        let bytes = response.into_body().collect().await?.to_bytes();
        Ok(String::from_utf8(bytes.to_vec())?)
    }

    #[tokio::test]
    async fn page_et_fichiers() -> anyhow::Result<()> {
        let test = Test::new().await?;
        let page = |locale: Option<&str>| {
            let mut request = Request::get(format!("{PREFIX}/"));
            if let Some(locale) = locale {
                request = request.header(LOCALE_HEADER, locale);
            }
            request.body(Body::empty())
        };
        let french = test.send(page(Some("fr_FR"))?).await?;
        assert_eq!(french.status(), StatusCode::OK);
        assert!(
            french.headers()[CONTENT_SECURITY_POLICY]
                .to_str()?
                .contains("default-src 'self'")
        );
        assert_eq!(french.headers()[X_FRAME_OPTIONS], "DENY");
        let french = text(french).await?;
        assert!(french.contains("<html lang=\"fr\""), "{french}");
        assert!(!french.contains("__LANG__"));
        let english = text(test.send(page(Some("en_US"))?).await?).await?;
        assert!(english.contains("<html lang=\"en\""));
        let german = text(test.send(page(Some("de_DE"))?).await?).await?;
        assert!(german.contains("<html lang=\"en\""));
        let default = text(test.send(page(None)?).await?).await?;
        assert!(default.contains("<html lang=\"fr\""));
        // No external resource: every address of the page is relative.
        for document in [french.as_str(), SCRIPT, STYLE] {
            for external in ["http://", "https://", "//cdn", "@import"] {
                assert!(!document.contains(external), "{external}");
            }
        }
        for (file, content_type) in [
            ("app.js", "text/javascript; charset=utf-8"),
            ("style.css", "text/css; charset=utf-8"),
            ("dmsans-latin-002a94d0.woff2", "font/woff2"),
            ("lapin.svg", "image/svg+xml"),
        ] {
            let response = test.get(file).await?;
            assert_eq!(response.status(), StatusCode::OK, "{file}");
            assert_eq!(response.headers()[CONTENT_TYPE], content_type);
        }
        let outside = test
            .send(Request::get("/sudoku/").body(Body::empty())?)
            .await?;
        assert_eq!(outside.status(), StatusCode::NOT_FOUND);
        Ok(())
    }

    #[tokio::test]
    async fn partie_par_l_api() -> anyhow::Result<()> {
        let test = Test::new().await?;
        let view = json(test.get("api/game").await?).await?;
        assert_eq!(view["clues"], CLUES);
        assert_eq!(view["level"], "easy");
        assert_eq!(view["won"], false);
        assert_eq!(view["rabbit"], false);
        assert_eq!(view["version"], 0);
        assert!(view["instance"].is_u64());
        assert!(
            view.get("solution").is_none(),
            "the solution stays on the server"
        );

        let moved = json(test.post("api/cell", r#"{"cell": 2, "digit": 5}"#).await?).await?;
        assert_eq!(moved["conflicts"], json!([0, 2]));
        assert_eq!(moved["version"], 1);
        let noted = json(test.post("api/note", r#"{"cell": 3, "digit": 6}"#).await?).await?;
        assert_eq!(noted["notes"][3], 1 << 6);
        let hinted = json(test.post("api/hint", "{}").await?).await?;
        assert_eq!(hinted["revealed"].as_array().map(Vec::len), Some(1));

        // Refusals.
        let clue = test.post("api/cell", r#"{"cell": 0, "digit": 1}"#).await?;
        assert_eq!(clue.status(), StatusCode::CONFLICT);
        assert_eq!(json(clue).await?["message"], "This cell cannot change.");
        let digit = test.post("api/cell", r#"{"cell": 2, "digit": 10}"#).await?;
        assert_eq!(digit.status(), StatusCode::BAD_REQUEST);
        assert_eq!(json(digit).await?["message"], "Invalid move.");
        for body in [
            r#"{"cell": 81, "digit": 1}"#,
            r#"{"cell": 2}"#,
            r#"{"cell": -1, "digit": 1}"#,
            r#"{"cell": 2, "digit": 300}"#,
            "x",
            r#"{"cell": 2, "digit": 1, "x": 0}"#,
        ] {
            let response = test.post("api/cell", body).await?;
            assert!(response.status().is_client_error(), "{body}");
            assert_eq!(json(response).await?["status"], "error", "{body}");
        }
        let level = test.post("api/new", r#"{"level": "impossible"}"#).await?;
        assert!(level.status().is_client_error());
        let large = test
            .post(
                "api/cell",
                &format!(
                    r#"{{"cell": 2, "digit": 1, "pad": "{}"}}"#,
                    " ".repeat(2000)
                ),
            )
            .await?;
        assert_eq!(large.status(), StatusCode::PAYLOAD_TOO_LARGE);

        // Saved: a new program finds the game as it is. The hint was drawn at
        // random and may have removed the note of cell 3 (a revealed 6 next
        // to it), so the expected notes are those of the game, not a constant.
        let notes = test.shared.game().notes.0;
        test.saved(|game| game.notes.0 == notes).await?;

        // Solved through the API.
        let solution: Grid = SOLUTION.parse().unwrap_or_default();
        let clues: Grid = CLUES.parse().unwrap_or_default();
        let mut last = Value::Null;
        for index in 0..grid::CELLS {
            let revealed = test.shared.game().revealed.contains(&grid::cell(index));
            if clues.0[index] == 0 && !revealed {
                let body = format!(r#"{{"cell": {index}, "digit": {}}}"#, solution.0[index]);
                last = json(test.post("api/cell", &body).await?).await?;
            }
        }
        assert_eq!(last["won"], true);
        assert_eq!(last["progress"], 1.0);
        assert_eq!(last["clock_stops_in"], 0);
        test.saved(|game| game.won).await?;

        // A new game.
        let new = json(test.post("api/new", r#"{"level": "hard"}"#).await?).await?;
        assert_eq!(new["level"], "hard");
        assert_eq!(new["won"], false);
        assert_eq!(new["elapsed"], 0);
        assert_ne!(new["clues"], CLUES);
        Ok(())
    }

    /// A change from another site, or not in JSON: refused.
    #[tokio::test]
    async fn requetes_d_ailleurs() -> anyhow::Result<()> {
        let test = Test::new().await?;
        let post = |origin: Option<&str>, content_type: &str| {
            let mut request = Request::post(format!("{PREFIX}/api/cell"))
                .header(HOST, "lapin.local")
                .header(CONTENT_TYPE, content_type);
            if let Some(origin) = origin {
                request = request.header(ORIGIN, origin);
            }
            request.body(Body::from(r#"{"cell": 2, "digit": 4}"#))
        };
        for origin in [
            "http://evil.example",
            "null",
            "http://lapin.local.evil.example",
        ] {
            let response = test.send(post(Some(origin), "application/json")?).await?;
            assert_eq!(response.status(), StatusCode::FORBIDDEN, "{origin}");
            assert_eq!(json(response).await?["message"], "Origin checking failed.");
        }
        let form = test
            .send(post(
                Some("http://lapin.local"),
                "application/x-www-form-urlencoded",
            )?)
            .await?;
        assert_eq!(form.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
        let text_plain = test.send(post(None, "text/plain")?).await?;
        assert_eq!(text_plain.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
        assert_eq!(test.shared.game().entries.0[2], 0, "nothing played");
        // From the rabbit, with or without Origin.
        let https = test
            .send(post(Some("https://lapin.local"), "application/json")?)
            .await?;
        assert_eq!(https.status(), StatusCode::OK);
        let without = test.send(post(None, "application/json")?).await?;
        assert_eq!(without.status(), StatusCode::OK);
        Ok(())
    }

    async fn next_frame(body: &mut Body) -> anyhow::Result<String> {
        let frame = tokio::time::timeout(WAIT, body.frame())
            .await?
            .ok_or_else(|| anyhow::anyhow!("end of the stream"))??;
        let data = frame.into_data().map_err(|_| anyhow::anyhow!("not data"))?;
        Ok(String::from_utf8(data.to_vec())?)
    }

    /// The event stream sends the game at once, then at each change.
    #[tokio::test]
    async fn flux_d_evenements() -> anyhow::Result<()> {
        let test = Test::new().await?;
        let response = test.get("api/events").await?;
        assert_eq!(response.headers()[CONTENT_TYPE], "text/event-stream");
        let mut body = response.into_body();
        let first = next_frame(&mut body).await?;
        assert!(first.starts_with("event: game\ndata: {"), "{first}");
        assert!(first.contains("\"version\":0"));
        test.shared.hint();
        let second = next_frame(&mut body).await?;
        assert!(second.contains("\"version\":1"), "{second}");
        assert!(second.contains("\"revealed\":["), "{second}");
        // The stream does not count as activity.
        assert!(test.shared.activity.idle_for() > Duration::ZERO);
        // It ends when the program stops.
        test.shared.close();
        let end = tokio::time::timeout(WAIT, body.frame()).await?;
        assert!(end.is_none());
        Ok(())
    }

    /// At most MAX_STREAMS streams at once; each one ends after its
    /// lifetime with `renew`.
    #[tokio::test]
    async fn flux_limites() -> anyhow::Result<()> {
        let lifetime = Duration::from_millis(300);
        let test = Test::with(&nowhere().await?, lifetime, tempfile::tempdir()?)?;
        let mut open = Vec::new();
        for _ in 0..MAX_STREAMS {
            let response = test.get("api/events").await?;
            assert_eq!(response.status(), StatusCode::OK);
            let mut body = response.into_body();
            next_frame(&mut body).await?;
            open.push(body);
        }
        let refused = test.get("api/events").await?;
        assert_eq!(refused.status(), StatusCode::SERVICE_UNAVAILABLE);
        // One closed by the page: a new one can open.
        drop(open.pop());
        let again = test.get("api/events").await?;
        assert_eq!(again.status(), StatusCode::OK);
        // Old enough: `renew`, then the end, and the place is given back.
        let mut body = again.into_body();
        next_frame(&mut body).await?;
        let renew = next_frame(&mut body).await?;
        assert!(renew.starts_with("event: renew\n"), "{renew}");
        let end = tokio::time::timeout(WAIT, body.frame()).await?;
        assert!(end.is_none());
        drop(body);
        assert_eq!(test.get("api/events").await?.status(), StatusCode::OK);
        Ok(())
    }

    /// A refused move, a hint once won, a note: nothing saved or sent that
    /// did not change; the LEDs only when the progress changes.
    #[tokio::test]
    async fn coup_refuse_sans_effet() -> anyhow::Result<()> {
        let (test, mut nabd) = FakeNabd::with_game(STREAM_LIFETIME).await?;
        // A note: saved and shown on the page, the LEDs unchanged.
        test.post("api/note", r#"{"cell": 2, "digit": 4}"#).await?;
        assert_eq!(test.version(), 1);
        // Refused, or emptying an empty cell without notes: nothing.
        for body in [
            r#"{"cell": 0, "digit": 1}"#,
            r#"{"cell": 2, "digit": 10}"#,
            r#"{"cell": 5, "digit": 0}"#,
        ] {
            test.post("api/cell", body).await?;
        }
        assert_eq!(test.version(), 1);
        test.post("api/cell", r#"{"cell": 2, "digit": 4}"#).await?;
        assert_eq!(test.version(), 2);
        // The first packet: the progress of that move (not of the note).
        let info = nabd.packet().await?;
        assert_eq!(info["type"], "info", "{info}");
        assert!(info["animation"].is_object(), "{info}");
        test.post("api/cell", r#"{"cell": 2, "digit": 4}"#).await?;
        assert_eq!(test.version(), 2, "the same digit again");
        // Won by the hints, each one a progress; the info removed at the
        // victory (the rabbit is not idle: no dance).
        while !test.shared.game().won {
            test.shared.hint();
            let info = nabd.packet().await?;
            assert_eq!(info["type"], "info", "{info}");
            if test.shared.game().won {
                assert_eq!(info, crate::rabbit::no_progress_info());
            }
        }
        // A hint once won: nothing, not even to nabd.
        let version = test.version();
        assert_eq!(json(test.post("api/hint", "{}").await?).await?["won"], true);
        assert_eq!(test.version(), version);
        test.shared.show_progress();
        assert_eq!(nabd.packet().await?, crate::rabbit::no_progress_info());
        Ok(())
    }

    /// A click of the button gives a hint only while a page is open and the
    /// rabbit is idle.
    #[tokio::test]
    async fn clic_hors_partie() -> anyhow::Result<()> {
        let (test, mut nabd) = FakeNabd::with_game(STREAM_LIFETIME).await?;
        nabd.state("idle", &test).await?;
        test.shared.button_hint();
        assert_eq!(test.version(), 0, "no page open");
        let page = test.get("api/events").await?;
        let mut body = page.into_body();
        next_frame(&mut body).await?;
        nabd.state("asleep", &test).await?;
        test.shared.button_hint();
        assert_eq!(test.version(), 0, "asleep");
        nabd.state("idle", &test).await?;
        test.shared.button_hint();
        assert_eq!(test.version(), 1);
        assert!(next_frame(&mut body).await?.contains("\"version\":1"));
        // The page is gone: no more hints.
        drop(body);
        test.shared.button_hint();
        assert_eq!(test.version(), 1);
        Ok(())
    }

    /// Another instance of the program starts its versions from 0 again:
    /// its instance differs (the page takes its game).
    #[tokio::test]
    async fn instances() -> anyhow::Result<()> {
        let first = Test::new().await?;
        first.shared.hint();
        let second = Test::new().await?;
        let (a, b) = (first.shared.view(), second.shared.view());
        assert_eq!((a.version, b.version), (1, 0));
        // Drawn at random: equal once in four billion.
        assert_ne!(a.instance, b.instance);
        Ok(())
    }

    /// A request dropped half-way (the page closed during a new game)
    /// does not keep the program from stopping once idle.
    #[tokio::test]
    async fn requete_abandonnee() -> anyhow::Result<()> {
        let test = Test::new().await?;
        let request = test.post("api/new", r#"{"level": "hard"}"#);
        let _ = tokio::time::timeout(Duration::from_millis(1), request).await;
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(test.shared.activity.idle_for() >= Duration::from_millis(50));
        Ok(())
    }

    /// The game cannot be written: the move still plays, the error is
    /// logged, and no file is left next to the game.
    #[tokio::test]
    async fn enregistrement_impossible() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        // A folder where the file goes: refused even to root.
        std::fs::create_dir_all(directory.path().join(STATE_FILE).join("dedans"))?;
        let test = Test::with(&nowhere().await?, STREAM_LIFETIME, directory)?;
        let moved = test.post("api/cell", r#"{"cell": 2, "digit": 4}"#).await?;
        assert_eq!(moved.status(), StatusCode::OK);
        assert_eq!(test.shared.game().entries.0[2], 4);
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert!(!test.directory.path().join("partie.json.nouveau").exists());
        Ok(())
    }

    #[test]
    fn langues() -> anyhow::Result<()> {
        let with = |locale: &str| -> anyhow::Result<HeaderMap> {
            let mut headers = HeaderMap::new();
            headers.insert(LOCALE_HEADER, HeaderValue::from_str(locale)?);
            Ok(headers)
        };
        assert_eq!(language(&with("fr_FR")?), "fr");
        assert_eq!(language(&with("en_GB")?), "en");
        assert_eq!(language(&with("ja_JP")?), "en");
        assert_eq!(language(&HeaderMap::new()), "fr");
        Ok(())
    }
}
