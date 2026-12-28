//! The HTTP address of the automations: `POST /api/command` on the rabbit
//! (nginx passes it to the socket [`SOCKET`] of nabz), for the same
//! commands as MQTT (`crate::control`).
//!
//! The request: `Authorization: Bearer <token>` (the token of the row,
//! shown once by the card), and a JSON body `{"command": <name>, "value":
//! <text or number>}` (`value` may be left out for the buttons: `PRESS`). The answer:
//! JSON, `{"ok": true, "command": <name>}`, or `{"ok": false, "error":
//! <code>}` with its status (see [`refusal`]).
//!
//! Off by default (403 until the row allows it). Bounded: [`MAX_BODY`]
//! bytes, read within [`READ_WITHIN`]; [`RATE`] requests per minute with
//! the token, and as many without it, counted apart (wrong tokens cannot
//! hold up the right one), [`FLOOD`] in all; [`CONNECTIONS`] connections
//! at once, each closed after [`CONNECTION_WITHIN`]; only nginx (www-data),
//! root and nabz itself may connect (the third-party applications, whose
//! sandbox hides /run/nabz too, never). The token is compared by its
//! SHA-256, in constant time. The logs name the command only.

use std::future::Future;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;

use anyhow::Result;
use axum::Router;
use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use nabweb_settings::secret::token_hash;
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::time::{Instant, Sleep};

use crate::control::{self, Control, Refusal};

/// Where nabz listens (nabz.service makes /run/nabz; nginx-site.conf
/// passes `/api/command` here).
pub const SOCKET: &str = "/run/nabz/automatisations.sock";
/// The path of the address.
pub const PATH: &str = "/api/command";
/// Largest body (a text to say is at most 4 × 255 bytes).
pub const MAX_BODY: usize = 2048;
/// Requests per minute with the right token; as many with a wrong one or
/// none, counted apart.
pub const RATE: u32 = 30;
/// Requests per minute in all, before the row is read (PostgreSQL spared).
pub const FLOOD: u32 = 300;
/// A body is read within this.
const READ_WITHIN: Duration = Duration::from_secs(5);
/// Connections served at once (nginx opens one per request); the others
/// wait in the queue of the socket.
pub const CONNECTIONS: usize = 16;
/// A connection is closed after this, idle or not: none holds its place
/// for ever.
pub const CONNECTION_WITHIN: Duration = Duration::from_secs(15);

/// The requests of the current minute.
#[derive(Debug)]
struct Window {
    started: Instant,
    count: u32,
}

/// A fixed window of a minute, of `per_minute` requests.
#[derive(Debug)]
pub struct Limiter {
    window: Mutex<Window>,
    per_minute: u32,
}

impl Limiter {
    pub fn new(now: Instant, per_minute: u32) -> Limiter {
        Limiter {
            window: Mutex::new(Window {
                started: now,
                count: 0,
            }),
            per_minute,
        }
    }

    /// Whether a request at `now` is let in; if not, the seconds until the
    /// next minute.
    pub fn admit(&self, now: Instant) -> Result<(), u64> {
        const MINUTE: Duration = Duration::from_secs(60);
        let Ok(mut window) = self.window.lock() else {
            return Err(MINUTE.as_secs());
        };
        if now.duration_since(window.started) >= MINUTE {
            window.started = now;
            window.count = 0;
        }
        if window.count >= self.per_minute {
            let left = MINUTE.saturating_sub(now.duration_since(window.started));
            return Err(left.as_secs().max(1));
        }
        window.count += 1;
        Ok(())
    }
}

/// What the address needs.
struct Api {
    control: Control,
    /// Every request, before the row is read.
    flood: Limiter,
    /// The requests with a wrong token, or none.
    refused: Limiter,
    /// The requests with the right token.
    admitted: Limiter,
}

/// Whether the headers carry the token whose hash is `expected` (none
/// kept: never). The scheme `Bearer`, in any case (RFC 7235).
fn authorized(headers: &HeaderMap, expected: &str) -> bool {
    let token = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split_once(' '))
        .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("Bearer"))
        .map(|(_, token)| token.trim());
    match token {
        Some(token) if !token.is_empty() && !expected.is_empty() => {
            crate::services::same_secret(&token_hash(token), expected)
        }
        _ => false,
    }
}

/// An answer in JSON.
fn answer(status: StatusCode, body: Value) -> Response {
    (
        status,
        [(header::CONTENT_TYPE, "application/json")],
        body.to_string(),
    )
        .into_response()
}

fn failure(status: StatusCode, code: &str) -> Response {
    answer(status, json!({"ok": false, "error": code}))
}

/// 429, and when to try again.
fn too_many(wait: u64) -> Response {
    let mut refused = failure(StatusCode::TOO_MANY_REQUESTS, "too_many_requests");
    if let Ok(value) = HeaderValue::from_str(&wait.to_string()) {
        refused.headers_mut().insert(header::RETRY_AFTER, value);
    }
    refused
}

/// The status of a command refused: 409 (the rabbit cannot now, or the
/// row does not allow it), 503 (nabd away, the settings unreadable).
pub fn refusal(refusal: Refusal) -> StatusCode {
    use crate::actions::{PodcastRefusal, WeatherRefusal};
    // Every refusal named: a new one has to choose its status.
    match refusal {
        Refusal::Nabd
        | Refusal::Podcast(PodcastRefusal::Unreadable)
        | Refusal::Weather(WeatherRefusal::Unreadable) => StatusCode::SERVICE_UNAVAILABLE,
        Refusal::NotIdle
        | Refusal::Asleep
        | Refusal::NoChoreography
        | Refusal::RebootNotAllowed
        | Refusal::SayQueueFull
        | Refusal::Podcast(PodcastRefusal::Unknown | PodcastRefusal::NotDownloaded)
        | Refusal::Weather(WeatherRefusal::NoPlace) => StatusCode::CONFLICT,
    }
}

/// The commands whose value is `PRESS`, which a body may leave out.
const PRESSED: [&str; 4] = ["taichi", "mood", "weather", "reboot"];

/// The command of a body: `Err` is the code of the refusal.
pub fn command_of(body: &[u8]) -> Result<control::Command, &'static str> {
    let request: Value = serde_json::from_slice(body).map_err(|_| "invalid_json")?;
    let name = request["command"].as_str().ok_or("invalid_json")?;
    // The name first: an unknown command is said so, whatever its value.
    if !control::NAMES.contains(&name) {
        return Err("unknown_command");
    }
    let value = match &request["value"] {
        // The buttons only: a text to say is never `PRESS`.
        Value::Null if PRESSED.contains(&name) => "PRESS".to_owned(),
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        _ => return Err("invalid_value"),
    };
    control::parse(name, &value).ok_or("invalid_value")
}

async fn command(State(api): State<Arc<Api>>, headers: HeaderMap, body: Body) -> Response {
    if let Err(wait) = api.flood.admit(Instant::now()) {
        return too_many(wait);
    }
    let settings = match super::settings(&api.control.db).await {
        Ok(settings) => settings,
        Err(error) => {
            tracing::warn!(%error, "automations: row unreadable");
            return failure(StatusCode::SERVICE_UNAVAILABLE, "settings_unreadable");
        }
    };
    // The token before the switch, once there is one: without it, nothing
    // is learnt, not even whether the commands are on.
    let authorized = authorized(&headers, &settings.token_hash);
    if !authorized && !settings.token_hash.is_empty() {
        if let Err(wait) = api.refused.admit(Instant::now()) {
            return too_many(wait);
        }
        tracing::warn!("automations: request without the right token");
        let mut refused = failure(StatusCode::UNAUTHORIZED, "unauthorized");
        refused
            .headers_mut()
            .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
        return refused;
    }
    // No token was ever made: the commands were never allowed.
    if !authorized || !settings.enabled || !settings.commands {
        return failure(StatusCode::FORBIDDEN, "disabled");
    }
    if let Err(wait) = api.admitted.admit(Instant::now()) {
        return too_many(wait);
    }
    let body = match tokio::time::timeout(READ_WITHIN, axum::body::to_bytes(body, MAX_BODY)).await {
        Err(_) => return failure(StatusCode::REQUEST_TIMEOUT, "timeout"),
        Ok(Err(_)) => return failure(StatusCode::PAYLOAD_TOO_LARGE, "too_large"),
        Ok(Ok(body)) => body,
    };
    let command = match command_of(&body) {
        Ok(command) => command,
        Err(code) => return failure(StatusCode::BAD_REQUEST, code),
    };
    let name = command.name();
    match api
        .control
        .perform("automations", command, settings.allow_reboot)
        .await
    {
        Ok(()) => answer(StatusCode::OK, json!({"ok": true, "command": name})),
        Err(refused) => failure(refusal(refused), refused.code()),
    }
}

async fn not_found() -> Response {
    failure(StatusCode::NOT_FOUND, "not_found")
}

async fn method_not_allowed() -> Response {
    failure(StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed")
}

/// The routes of the address.
fn router(control: Control) -> Router {
    let now = Instant::now();
    let api = Arc::new(Api {
        control,
        flood: Limiter::new(now, FLOOD),
        refused: Limiter::new(now, RATE),
        admitted: Limiter::new(now, RATE),
    });
    Router::new()
        .route(PATH, post(command))
        .method_not_allowed_fallback(method_not_allowed)
        .fallback(not_found)
        .with_state(api)
}

/// Serves the address on `socket` until nabz stops. Without its folder
/// (nabz not started by nabz.service: a test, a development machine), it
/// waits for ever, without failing.
pub async fn serve(control: Control, socket: &Path) -> Result<()> {
    if !socket.parent().is_some_and(Path::is_dir) {
        tracing::info!("automations: no folder for the socket, no HTTP address");
        return std::future::pending().await;
    }
    // A socket left by the previous nabz.
    let _ = std::fs::remove_file(socket);
    let listener = UnixListener::bind(socket)?;
    // nginx (www-data) connects to it, so open to all; the users are
    // checked at each connection, the token at each request.
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(socket, std::fs::Permissions::from_mode(0o666))?;
    }
    // root, nabz itself (the owner of the socket), and nginx.
    let mut users = vec![0, std::fs::metadata(socket)?.uid()];
    match std::fs::read_to_string("/etc/passwd")
        .ok()
        .and_then(|passwd| uid_of(&passwd, "www-data"))
    {
        Some(uid) => users.push(uid),
        None => tracing::warn!("automations: no user www-data, nginx cannot reach the address"),
    }
    let guarded = Guarded::new(listener, users, CONNECTIONS, CONNECTION_WITHIN);
    axum::serve(guarded, router(control)).await?;
    anyhow::bail!("the HTTP address of the automations stopped")
}

/// The uid of `user` in the text of /etc/passwd.
fn uid_of(passwd: &str, user: &str) -> Option<u32> {
    passwd.lines().find_map(|line| {
        let mut fields = line.split(':');
        (fields.next() == Some(user))
            .then(|| fields.nth(1)?.parse().ok())
            .flatten()
    })
}

/// The socket, for some users only, a few connections at a time, each one
/// for a while only.
struct Guarded {
    listener: UnixListener,
    users: Vec<u32>,
    places: Arc<Semaphore>,
    within: Duration,
}

impl Guarded {
    fn new(listener: UnixListener, users: Vec<u32>, places: usize, within: Duration) -> Guarded {
        Guarded {
            listener,
            users,
            places: Arc::new(Semaphore::new(places)),
            within,
        }
    }
}

impl axum::serve::Listener for Guarded {
    type Io = Bounded;
    type Addr = tokio::net::unix::SocketAddr;

    async fn accept(&mut self) -> (Bounded, Self::Addr) {
        loop {
            // A place first: until one is free, the connections wait.
            let Ok(place) = Arc::clone(&self.places).acquire_owned().await else {
                return std::future::pending().await;
            };
            let (stream, address) = match self.listener.accept().await {
                Ok(accepted) => accepted,
                Err(_) => {
                    // Out of files, most likely: wait for some to close.
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    continue;
                }
            };
            if !stream
                .peer_cred()
                .is_ok_and(|peer| self.users.contains(&peer.uid()))
            {
                // Debug only: an application could fill the journal.
                tracing::debug!("automations: connection of another user refused");
                continue;
            }
            let bounded = Bounded {
                stream,
                _place: place,
                deadline: Box::pin(tokio::time::sleep(self.within)),
            };
            return (bounded, address);
        }
    }

    fn local_addr(&self) -> io::Result<Self::Addr> {
        self.listener.local_addr()
    }
}

/// A connection that fails once its time is over, and keeps its place
/// until it closes.
struct Bounded {
    stream: UnixStream,
    _place: OwnedSemaphorePermit,
    deadline: Pin<Box<Sleep>>,
}

impl Bounded {
    /// The error of a connection whose time is over (and the wake-up for
    /// it, the deadline being polled).
    fn over(&mut self, cx: &mut Context<'_>) -> Option<io::Error> {
        self.deadline
            .as_mut()
            .poll(cx)
            .is_ready()
            .then(|| io::ErrorKind::TimedOut.into())
    }
}

impl AsyncRead for Bounded {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        if let Some(error) = this.over(cx) {
            return Poll::Ready(Err(error));
        }
        Pin::new(&mut this.stream).poll_read(cx, buf)
    }
}

impl AsyncWrite for Bounded {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        if let Some(error) = this.over(cx) {
            return Poll::Ready(Err(error));
        }
        Pin::new(&mut this.stream).poll_write(cx, buf)
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().stream).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().stream).poll_shutdown(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tower::ServiceExt;

    #[test]
    fn limits() {
        let start = Instant::now();
        let limiter = Limiter::new(start, RATE);
        for _ in 0..RATE {
            assert_eq!(limiter.admit(start), Ok(()));
        }
        assert_eq!(limiter.admit(start + Duration::from_secs(20)), Err(40));
        assert_eq!(limiter.admit(start + Duration::from_secs(60)), Ok(()));
    }

    #[test]
    fn tokens() {
        let expected = token_hash("le jeton");
        let headers = |value: &str| {
            let mut headers = HeaderMap::new();
            if let Ok(value) = HeaderValue::from_str(value) {
                headers.insert(header::AUTHORIZATION, value);
            }
            headers
        };
        assert!(authorized(&headers("Bearer le jeton"), &expected));
        // The scheme in any case (RFC 7235).
        assert!(authorized(&headers("bearer le jeton"), &expected));
        assert!(authorized(&headers("BEARER  le jeton "), &expected));
        for wrong in [
            "Bearer autre",
            "le jeton",
            "Basic le jeton",
            "Bearer ",
            "Bearerle jeton",
            "",
        ] {
            assert!(!authorized(&headers(wrong), &expected), "{wrong}");
        }
        // No token kept: nothing is authorized, not even an empty one.
        assert!(!authorized(&headers("Bearer le jeton"), ""));
        assert!(!authorized(&headers("Bearer "), &token_hash("")));
        assert_eq!(expected.len(), 64);
    }

    #[test]
    fn users() {
        let passwd = "root:x:0:0:root:/root:/bin/bash\n\
                      www-data:x:33:33:www-data:/var/www:/usr/sbin/nologin\n\
                      www:x:34:34::/:/bin/false\n";
        assert_eq!(uid_of(passwd, "root"), Some(0));
        assert_eq!(uid_of(passwd, "www-data"), Some(33));
        assert_eq!(uid_of(passwd, "www"), Some(34));
        assert_eq!(uid_of(passwd, "nabz"), None);
        assert_eq!(uid_of("www-data:x:pas un nombre", "www-data"), None);
        assert_eq!(uid_of("", "www-data"), None);
    }

    /// Connections opened and left silent hold their place for a while
    /// only: a request beyond them is answered once their time is over,
    /// and they are closed. A user not allowed is refused at once.
    #[tokio::test]
    async fn idle_connections_do_not_starve() -> anyhow::Result<()> {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let folder = tempfile::tempdir()?;
        let socket = folder.path().join("automatisations.sock");
        let me = {
            let listener = UnixListener::bind(&socket)?;
            let me = std::fs::metadata(&socket)?.uid();
            let within = Duration::from_millis(300);
            let guarded = Guarded::new(listener, vec![me], 8, within);
            tokio::spawn(async move {
                let app = Router::new().fallback(not_found);
                axum::serve(guarded, app).await
            });
            me
        };
        let mut idle = Vec::new();
        for _ in 0..50 {
            idle.push(UnixStream::connect(&socket).await?);
        }
        let started = std::time::Instant::now();
        let mut asking = UnixStream::connect(&socket).await?;
        asking
            .write_all(b"POST /autre HTTP/1.1\r\nHost: x\r\nContent-Length: 0\r\n\r\n")
            .await?;
        let mut answer = [0u8; 12];
        tokio::time::timeout(Duration::from_secs(10), asking.read_exact(&mut answer)).await??;
        assert_eq!(&answer, b"HTTP/1.1 404");
        assert!(started.elapsed() < Duration::from_secs(10));
        // The first ones, served then out of time, were closed.
        let mut byte = [0u8; 1];
        let closed = tokio::time::timeout(Duration::from_secs(5), idle[0].read(&mut byte)).await?;
        assert!(matches!(closed, Ok(0) | Err(_)), "{closed:?}");
        // Another user: refused, its place given back.
        let folder = tempfile::tempdir()?;
        let other = folder.path().join("autre.sock");
        let listener = UnixListener::bind(&other)?;
        let guarded = Guarded::new(
            listener,
            vec![me.wrapping_add(1)],
            1,
            Duration::from_secs(60),
        );
        tokio::spawn(async move { axum::serve(guarded, Router::new().fallback(not_found)).await });
        for _ in 0..3 {
            let mut refused = UnixStream::connect(&other).await?;
            let read =
                tokio::time::timeout(Duration::from_secs(5), refused.read(&mut byte)).await?;
            assert!(matches!(read, Ok(0) | Err(_)), "{read:?}");
        }
        Ok(())
    }

    /// The commands of a body: those of MQTT, read by the same function.
    #[test]
    fn bodies() {
        use control::{Command, Side};
        let of = |body: &str| command_of(body.as_bytes());
        assert_eq!(of(r#"{"command":"taichi"}"#), Ok(Command::Taichi));
        assert_eq!(
            of(r#"{"command":"say","value":"Bonjour"}"#),
            Ok(Command::Say("Bonjour".to_owned()))
        );
        assert_eq!(
            of(r#"{"command":"ear_left","value":8}"#),
            Ok(Command::Ear(Side::Left, 8))
        );
        assert_eq!(
            of(r#"{"command":"ear_right","value":"8.0"}"#),
            Ok(Command::Ear(Side::Right, 8))
        );
        assert_eq!(
            of(r#"{"command":"sleep","value":"ON"}"#),
            Ok(Command::Sleep(true))
        );
        // Every value MQTT reads, read the same.
        for (name, value) in [
            ("sleep", "OFF"),
            ("choreography", "fete"),
            ("podcast", "Pompon"),
            ("mood", "PRESS"),
            ("reboot", "PRESS"),
            ("say", "漢"),
        ] {
            let body = json!({"command": name, "value": value}).to_string();
            assert_eq!(of(&body).ok(), control::parse(name, value), "{body}");
        }
        for (body, code) in [
            ("pas du JSON", "invalid_json"),
            ("[]", "invalid_json"),
            (r#"{"value":"ON"}"#, "invalid_json"),
            (r#"{"command":"shutdown"}"#, "unknown_command"),
            // Unknown, whatever its value.
            (r#"{"command":"shutdown","value":true}"#, "unknown_command"),
            (r#"{"command":"x","value":[1]}"#, "unknown_command"),
            (r#"{"command":"sleep","value":"on"}"#, "invalid_value"),
            (r#"{"command":"sleep","value":true}"#, "invalid_value"),
            (r#"{"command":"ear_left","value":17}"#, "invalid_value"),
            (r#"{"command":"say","value":"a\nb"}"#, "invalid_value"),
            (r#"{"command":"say"}"#, "invalid_value"),
        ] {
            assert_eq!(of(body), Err(code), "{body}");
        }
    }

    /// The address before any command: the limits, the switch, the token.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn the_address_postgres() -> anyhow::Result<()> {
        let db = Arc::new(crate::testdb::scratch_database("nabz_automatisations").await?);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?.to_string();
        let (connected, accepted) =
            tokio::join!(crate::nabd::Nabd::connect(&address, &[]), listener.accept());
        let (nabd, state, reader) = connected?;
        tokio::spawn(reader.run());
        let (_nabd_side, _) = accepted?;
        let (speaker, _texts) = crate::messages::Speaker::new();
        let app = router(Control {
            db: Arc::clone(&db),
            nabd: Arc::new(nabd),
            state,
            bedtime: Arc::default(),
            speaker,
        });
        let request =
            |token: Option<&str>, body: &str| -> anyhow::Result<axum::http::Request<Body>> {
                let mut request = axum::http::Request::post(PATH);
                if let Some(token) = token {
                    request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
                }
                Ok(request.body(Body::from(body.to_owned()))?)
            };
        let send = |request: axum::http::Request<Body>| {
            let app = app.clone();
            async move {
                let response = app.oneshot(request).await?;
                let status = response.status();
                let body = axum::body::to_bytes(response.into_body(), 4096).await?;
                anyhow::Ok((status, serde_json::from_slice::<Value>(&body)?))
            }
        };
        let say = r#"{"command":"say","value":"Bonjour"}"#;
        // Off by default, even with a token.
        let (status, body) = send(request(Some("jeton"), say)?).await?;
        assert_eq!(
            (status, body["error"].clone()),
            (StatusCode::FORBIDDEN, json!("disabled"))
        );
        db.execute(
            "UPDATE nabautomationsd_config SET enabled = true, commands = true, token_hash = $1",
            &[&token_hash("jeton")],
        )
        .await?;
        for token in [None, Some("faux"), Some("")] {
            let (status, body) = send(request(token, say)?).await?;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{token:?}");
            assert_eq!(body["error"], "unauthorized");
        }
        let (status, body) = send(request(Some("jeton"), say)?).await?;
        assert_eq!(
            (status, body),
            (StatusCode::OK, json!({"ok": true, "command": "say"}))
        );
        let too_large = json!({"command": "say", "value": "a".repeat(MAX_BODY)}).to_string();
        let (status, body) = send(request(Some("jeton"), &too_large)?).await?;
        assert_eq!(
            (status, body["error"].clone()),
            (StatusCode::PAYLOAD_TOO_LARGE, json!("too_large"))
        );
        let (status, body) = send(request(Some("jeton"), r#"{"command":"reboot"}"#)?).await?;
        assert_eq!(
            (status, body["error"].clone()),
            (StatusCode::CONFLICT, json!("reboot_not_allowed"))
        );
        // The switch of the row turned off: the token is not enough; a
        // wrong one is told so, not whether the commands are on.
        db.execute("UPDATE nabautomationsd_config SET commands = false", &[])
            .await?;
        let (status, _) = send(request(Some("jeton"), say)?).await?;
        assert_eq!(status, StatusCode::FORBIDDEN);
        let (status, _) = send(request(Some("faux"), say)?).await?;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        db.execute("UPDATE nabautomationsd_config SET commands = true", &[])
            .await?;
        // Other paths and methods: JSON too.
        let (status, body) = send(axum::http::Request::get(PATH).body(Body::empty())?).await?;
        assert_eq!(
            (status, body["error"].clone()),
            (StatusCode::METHOD_NOT_ALLOWED, json!("method_not_allowed"))
        );
        let (status, _) =
            send(axum::http::Request::post("/api/autre").body(Body::empty())?).await?;
        assert_eq!(status, StatusCode::NOT_FOUND);
        // The limit of the minute for the wrong tokens (4 so far): 429
        // beyond it, even 100 of them; the right token still passes.
        let mut statuses = Vec::new();
        for _ in 0..100 {
            statuses.push(send(request(Some("faux"), say)?).await?.0);
        }
        let refused = RATE as usize - 4;
        assert!(
            statuses[..refused]
                .iter()
                .all(|status| *status == StatusCode::UNAUTHORIZED)
        );
        assert!(
            statuses[refused..]
                .iter()
                .all(|status| *status == StatusCode::TOO_MANY_REQUESTS)
        );
        let (status, _) = send(request(Some("jeton"), say)?).await?;
        assert_eq!(status, StatusCode::OK);
        Ok(())
    }
}
