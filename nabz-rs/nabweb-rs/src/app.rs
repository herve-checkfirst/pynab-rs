//! The application: shared state, routes, and the checks every request goes
//! through (activity, login, Origin, CSRF, security headers).

use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use askama::Template;
use axum::Router;
use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Request, State};
use axum::http::header::{
    ACCEPT, CONTENT_LANGUAGE, CONTENT_TYPE, HOST, LOCATION, ORIGIN, REFERRER_POLICY,
    X_CONTENT_TYPE_OPTIONS, X_FRAME_OPTIONS,
};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post, put};
use serde_json::{Value, json};

use crate::auth::{Auth, Session};
use crate::commands::Privileged;
use crate::db::{self, Database};
use crate::i18n::{Lang, to_language};
use crate::nabd::Nabd;
use crate::pages::{
    applis, backup, birthdays, books, choreographies, clock, eightball, externes, frequency, help,
    home, login, mastodon, messages, micro, mqtt, nabblockly, nabz, podcasts, presence, rfid, ssh,
    system, tags, telegram, upgrade, warren, weather,
};
use nabweb_settings::Settings;

/// Pages reachable without logging in: the login page, the shutdown
/// webhook of the NFC tag, which only answers the rabbit itself, the
/// return from a Mastodon instance (a navigation from another site: the
/// session cookie is not sent), which checks its OAuth state, and the
/// question of nginx for the third-party applications, which answers
/// whether there is a session.
const PUBLIC_PATHS: [&str; 4] = [
    "/login",
    "/nabz/shutdown",
    "/nabmastodond/oauthcb",
    "/session",
];
/// Largest form read to find its CSRF token (Django's
/// DATA_UPLOAD_MAX_MEMORY_SIZE).
const FORM_LIMIT: usize = 2_621_440;
const CSRF_HEADER: &str = "x-csrftoken";
const CSRF_FIELD: &str = "csrfmiddlewaretoken";

pub struct App {
    pub settings: Settings,
    pub db: Database,
    pub auth: Auth,
    pub nabd: Nabd,
    pub privileged: Privileged,
    /// Shared with the responses still being sent (`ActiveRequest`).
    pub activity: Arc<Activity>,
    pub sounds: nabz::SoundsCache,
    /// Client of the services of the Internet (`crate::http`).
    pub http: reqwest::Client,
    /// The last version published (System page, upgrade section).
    pub releases: upgrade::ReleaseCache,
    /// When the page last started an upgrade (`/upgrade/now`).
    pub upgrade_start: upgrade::StartMark,
    /// Held while an action of the cards that start and stop units runs
    /// (nabblockly, the third-party applications, the installation from an
    /// address, SSH): one after the other, the state read before an action
    /// still true when it runs.
    pub unit_actions: tokio::sync::Mutex<()>,
    /// A publication of a third-party application verified, waiting for
    /// its confirmation (Connections page); no await while it is held.
    pub pending_install: std::sync::Mutex<Option<externes::Pending>>,
    /// One verification of a publication at a time (up to 48 MiB in
    /// memory on a rabbit of 512 MiB).
    pub verifying: tokio::sync::Semaphore,
    /// One backup at a time (System page), held until its download ends.
    pub backups: Arc<tokio::sync::Semaphore>,
    /// One change of the saved choreographies at a time (files and usages).
    pub choreographies: tokio::sync::Mutex<()>,
    /// One change of the remembered tags at a time.
    pub remembered_tags: tokio::sync::Mutex<()>,
}

impl App {
    pub fn new(settings: Settings, auth: Auth) -> App {
        App {
            db: Database::new(&settings.database),
            nabd: Nabd::new(&settings.nabd),
            privileged: Privileged::new(&settings.sudo),
            activity: Arc::default(),
            sounds: nabz::SoundsCache::default(),
            http: crate::http::client(),
            releases: upgrade::ReleaseCache::default(),
            upgrade_start: upgrade::StartMark::default(),
            unit_actions: tokio::sync::Mutex::new(()),
            pending_install: std::sync::Mutex::new(None),
            verifying: tokio::sync::Semaphore::new(1),
            backups: Arc::new(tokio::sync::Semaphore::new(1)),
            choreographies: tokio::sync::Mutex::new(()),
            remembered_tags: tokio::sync::Mutex::new(()),
            settings,
            auth,
        }
    }

    /// Locale of the rabbit, which chooses the language of the pages.
    pub async fn locale(&self) -> Result<String, AppError> {
        Ok(db::locale(&*self.db.client().await?).await?)
    }

    /// Language and CSRF token of a settings card.
    pub async fn card(&self, session: &Session) -> Result<Card, AppError> {
        let locale = self.locale().await?;
        Ok(Card {
            lang: Lang::of_locale(&locale),
            csrf_token: self.auth.csrf_token(session),
            locale,
        })
    }

    /// Language and CSRF token of a card that reads nothing of the
    /// database (installation from an address, SSH): the locale of the
    /// rabbit, French if the database does not answer.
    pub async fn card_without_database(&self, session: &Session) -> Card {
        let locale = page_locale(self).await;
        Card {
            lang: Lang::of_locale(&locale),
            csrf_token: self.auth.csrf_token(session),
            locale,
        }
    }

    /// What the base template needs.
    pub fn page(&self, locale: &str, session: &Session, path: &'static str) -> Page {
        Page {
            lang: Lang::of_locale(locale),
            path,
            csrf_token: self.auth.csrf_token(session),
            hostname: hostname(),
            statics: Statics::of(&self.settings.static_dir),
        }
    }
}

pub fn router(app: Arc<App>) -> Router {
    Router::new()
        .route("/", get(home::index).post(home::set_locale))
        .route("/services/", get(home::services))
        .route("/services/status", get(home::services_status))
        // New in nabz 1.4: the links with other systems, apart from the
        // services.
        .route("/connections/", get(home::connections))
        // Not in Django's nabweb: the third-party applications (nabz 1.0),
        // installing one from an address and SSH (nabz 1.2).
        .route(
            "/services/applis/{name}",
            get(applis::card).post(applis::act),
        )
        .route("/session", get(applis::session))
        .route(
            "/services/externes",
            get(externes::card).post(externes::act),
        )
        .route("/system-info/ssh", get(ssh::card).post(ssh::act))
        // Django's APPEND_SLASH.
        .route(
            "/services",
            get(|| async { moved_permanently("/services/") }),
        )
        .route(
            "/connections",
            get(|| async { moved_permanently("/connections/") }),
        )
        .route("/rfid", get(|| async { moved_permanently("/rfid/") }))
        .route(
            "/system-info",
            get(|| async { moved_permanently("/system-info/") }),
        )
        .route("/help", get(|| async { moved_permanently("/help/") }))
        .route("/rfid/", get(rfid::page))
        .route("/rfid/read", post(rfid::read))
        .route("/rfid/write", post(rfid::write))
        // New in nabweb-rs: tags remembered by the rabbit (pynab #419).
        .route("/rfid/remember", post(rfid::remember))
        .route("/rfid/forget", post(rfid::forget))
        .route("/system-info/", get(system::page))
        .route("/system-info/password", post(system::change_password))
        // New in nabz 1.4: the backup, downloaded (nabzctl backup -).
        .route("/system-info/backup", post(backup::download))
        .route("/system-info/test/{test}", post(system::hardware_test))
        .route("/system-info/shutdown/{mode}", post(system::shutdown))
        .route("/micro", get(|| async { moved_permanently("/micro/") }))
        .route("/micro/", get(micro::page))
        .route("/micro/take", post(micro::take))
        .route("/micro/choose", post(micro::choose))
        .route("/micro/apply", post(micro::apply))
        .route("/micro/restore", post(micro::restore))
        // The upgrade is a section of the System page since nabz 1.4: the
        // old addresses lead there at once.
        .route(
            "/upgrade",
            get(|| async { moved_permanently("/system-info/#upgrade") }),
        )
        .route(
            "/upgrade/",
            get(|| async { moved_permanently("/system-info/#upgrade") }),
        )
        .route("/upgrade/status", get(upgrade::status))
        .route("/upgrade/checknow", post(upgrade::check_now))
        .route("/upgrade/now", get(upgrade::progress).post(upgrade::start))
        .route(
            "/choreographies",
            get(|| async { moved_permanently("/choreographies/") }),
        )
        .route("/choreographies/", get(choreographies::page))
        .route(
            "/choreographies/preview",
            post(choreographies::preview).layer(DefaultBodyLimit::max(choreographies::BODY_LIMIT)),
        )
        .route("/choreographies/stop", post(choreographies::stop))
        .route(
            "/choreographies/usages",
            get(choreographies::usages).put(choreographies::choose),
        )
        .route("/choreographies/library", get(choreographies::list))
        .route(
            "/choreographies/library/{name}",
            get(choreographies::open)
                .put(choreographies::save)
                .delete(choreographies::delete)
                .layer(DefaultBodyLimit::max(choreographies::BODY_LIMIT)),
        )
        .route(
            "/choreographies/library/{name}/chor",
            get(choreographies::download),
        )
        .route(
            "/choreographies/library/{name}/rename",
            post(choreographies::rename),
        )
        .route("/help/", get(help::help))
        .route("/help/weather", get(help::weather))
        .route("/help/airquality", get(help::air_quality))
        .route("/login", get(login::page).post(login::login))
        .route("/logout", post(login::logout))
        .route("/nabz/state", get(nabz::state))
        .route("/nabz/sleep", post(nabz::sleep))
        .route("/nabz/volume", get(nabz::volume).post(nabz::set_volume))
        .route("/nabz/sounds", get(nabz::sounds))
        .route("/nabz/sounds/play", post(nabz::play))
        .route("/nabz/shutdown", get(nabz::shutdown))
        .route(
            "/nabclockd/settings",
            get(clock::settings).post(clock::save),
        )
        .route(
            "/nabclockd/rfid-data",
            get(clock::rfid_data).post(clock::rfid_serialize),
        )
        .route(
            "/nab8balld/settings",
            get(eightball::settings).post(eightball::save),
        )
        .route(
            "/nab8balld/rfid-data",
            get(eightball::rfid_data).post(eightball::rfid_serialize),
        )
        .route(
            "/nabsurprised/settings",
            get(frequency::surprise_settings)
                .post(frequency::surprise_save)
                .put(frequency::surprise_now),
        )
        .route(
            "/nabsurprised/rfid-data",
            get(frequency::surprise_rfid_data).post(frequency::surprise_rfid_serialize),
        )
        .route(
            "/nabtaichid/settings",
            get(frequency::taichi_settings)
                .post(frequency::taichi_save)
                .put(frequency::taichi_now),
        )
        .route(
            "/nabtaichid/rfid-data",
            get(frequency::taichi_rfid_data).post(frequency::taichi_rfid_serialize),
        )
        .route(
            "/nabweatherd/settings",
            get(weather::weather_settings)
                .post(weather::weather_save)
                .put(weather::weather_now),
        )
        .route(
            "/nabweatherd/rfid-data",
            get(weather::weather_rfid_data).post(weather::weather_rfid_serialize),
        )
        .route(
            "/nabairqualityd/settings",
            get(weather::air_settings)
                .post(weather::air_save)
                .put(weather::air_now),
        )
        .route(
            "/nabairqualityd/rfid-data",
            get(weather::air_rfid_data).post(weather::air_rfid_serialize),
        )
        .route(
            "/nabiftttd/settings",
            get(tags::ifttt_settings).post(tags::ifttt_save),
        )
        .route(
            "/nabiftttd/rfid-data",
            get(tags::ifttt_rfid_data).post(tags::ifttt_rfid_serialize),
        )
        .route(
            "/nabradio/rfid-data",
            get(tags::radio_rfid_data).post(tags::radio_rfid_serialize),
        )
        .route(
            "/nabwebhook/rfid-data",
            get(tags::webhook_rfid_data).post(tags::webhook_rfid_serialize),
        )
        .route(
            "/nabbookd/settings",
            get(books::settings).post(books::settings),
        )
        // New in nabweb-rs: the tags that shut the rabbit down or reboot it.
        .route(
            "/nabshutdown/rfid-data",
            get(system::rfid_data).post(system::rfid_serialize),
        )
        // New in nabweb-rs: the tags that play a saved choreography.
        .route(
            "/nabchor/rfid-data",
            get(choreographies::rfid_data).post(choreographies::rfid_serialize),
        )
        .route(
            "/nabbookd/rfid-data",
            get(books::rfid_data).post(books::rfid_serialize),
        )
        .route(
            "/nabbirthdayd/settings",
            get(birthdays::settings)
                .post(birthdays::save)
                .put(birthdays::sing_now),
        )
        .route(
            "/nabmessagesd/settings",
            get(messages::settings)
                .post(messages::save)
                .put(messages::poll_now),
        )
        // New in nabweb-rs: the podcasts and their tags.
        .route(
            "/nabpodcastd/settings",
            get(podcasts::settings).post(podcasts::save),
        )
        .route(
            "/nabpodcastd/rfid-data",
            get(podcasts::rfid_data).post(podcasts::rfid_serialize),
        )
        // New in nabz: the welcome by phone (presence by Bluetooth).
        .route(
            "/nabpresenced/settings",
            get(presence::settings).post(presence::save),
        )
        // New in nabz: the warren (families of rabbits through Nostr).
        .route(
            "/nabwarrend/settings",
            get(warren::settings).post(warren::save),
        )
        // New in nabweb-rs: MQTT and Home Assistant.
        .route("/nabmqttd/settings", get(mqtt::settings).post(mqtt::save))
        .route(
            "/nabtelegramd/settings",
            get(telegram::settings).post(telegram::save),
        )
        .route(
            "/nabblockly/settings",
            get(nabblockly::settings).post(nabblockly::act),
        )
        .route("/nabmastodond/settings", get(mastodon::settings))
        .route(
            "/nabmastodond/connect",
            post(mastodon::connect).delete(mastodon::disconnect),
        )
        .route("/nabmastodond/oauthcb", get(mastodon::oauth_callback))
        .route("/nabmastodond/login", get(mastodon::login))
        .route(
            "/nabmastodond/wedding",
            put(mastodon::propose)
                .post(mastodon::answer_proposal)
                .delete(mastodon::divorce),
        )
        .layer(axum::middleware::from_fn_with_state(
            Arc::clone(&app),
            guard,
        ))
        .with_state(app)
}

/// What every settings card needs.
pub struct Card {
    pub lang: Lang,
    pub csrf_token: String,
    /// Locale of the rabbit, for the Content-Language of the answer.
    pub locale: String,
}

/// Common part of the pages (`base.html`).
pub struct Page {
    pub lang: Lang,
    /// Path of the page, which the menu highlights.
    pub path: &'static str,
    pub csrf_token: String,
    /// Name of the rabbit on the network, in the brand bar.
    pub hostname: String,
    pub statics: Statics,
}

impl Page {
    /// Whether the item `item` of the menu is the page shown: the
    /// Microphone page belongs to System, the animations to Help.
    pub fn is_current(&self, item: &str) -> bool {
        self.path == item
            || (item == "/system-info/" && self.path == "/micro/")
            || (item == "/help/" && self.path.starts_with("/help/"))
    }
}

/// The URLs of the static files of every page, versioned (`nabz_static`).
pub struct Statics {
    pub css: String,
    pub psyche_css: String,
    pub js: String,
}

impl Statics {
    pub fn of(static_dir: &std::path::Path) -> Statics {
        Statics {
            css: nabz_static(static_dir, "nabweb/nabz/nabz.css"),
            psyche_css: nabz_static(static_dir, "nabweb/nabz/nabz-psyche.css"),
            js: nabz_static(static_dir, "nabweb/nabz/nabz.js"),
        }
    }
}

/// The host name of the rabbit (`uname -n`).
pub fn hostname() -> String {
    rustix::system::uname()
        .nodename()
        .to_string_lossy()
        .into_owned()
}

/// Django's `{% nabz_static %}`: URL of a static file with `?v=` its
/// modification time, so that browsers reload the files of the nabz theme
/// after an update. `path` is relative to the static files (`NABWEB_STATIC`).
pub fn nabz_static(static_dir: &std::path::Path, path: &str) -> String {
    let version = std::fs::metadata(static_dir.join(path))
        .and_then(|metadata| metadata.modified())
        .ok()
        .and_then(|modified| modified.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |age| age.as_secs());
    format!("/static/{path}?v={version}")
}

/// A JSON body; a body that does not fit answers 400 in JSON, as every
/// route of the JSON pages (axum's `Json` would answer in text).
pub struct JsonBody<T>(pub T);

impl<S: Send + Sync, T: serde::de::DeserializeOwned> axum::extract::FromRequest<S> for JsonBody<T> {
    type Rejection = Response;

    async fn from_request(request: Request, state: &S) -> Result<Self, Self::Rejection> {
        match axum::Json::<T>::from_request(request, state).await {
            Ok(axum::Json(value)) => Ok(JsonBody(value)),
            Err(rejection) => Err(json_error(StatusCode::BAD_REQUEST, &rejection.body_text())),
        }
    }
}

/// The locale of the answers of the JSON pages: the rabbit's, French if
/// the database does not answer (as the login page).
pub async fn page_locale(app: &App) -> String {
    app.locale()
        .await
        .unwrap_or_else(|_| crate::i18n::DEFAULT_LOCALE.to_owned())
}

pub async fn page_lang(app: &App) -> Lang {
    Lang::of_locale(&page_locale(app).await)
}

pub const BUSY: &str = "The rabbit is busy: wait until it is idle, then try again.";
pub const ASLEEP: &str = "The rabbit is asleep: wake it up, then try again.";
pub const REFUSED: &str = "Nabd refused the request.";
pub const INVALID: &str = "Nabd sent an invalid packet.";

/// Why nabd could not be asked: the class for the scripts (`StateError`:
/// the rabbit is not idle), its state, and the msgid shown.
pub fn nabd_refusal(
    error: &crate::nabd::NabdError,
) -> (&'static str, Option<String>, &'static str) {
    use crate::nabd::NabdError;
    match error {
        NabdError::Busy(state) if state == "asleep" => ("StateError", Some(state.clone()), ASLEEP),
        NabdError::Busy(state) => ("StateError", Some(state.clone()), BUSY),
        NabdError::NotRunning => ("NabdError", None, "Nabd is not running."),
        NabdError::Unresponsive | NabdError::Timeout(_) => {
            ("NabdError", None, "Communication with Nabd timed out.")
        }
        NabdError::Closed => ("NabdError", None, "Nabd closed the connection."),
        NabdError::InvalidPacket | NabdError::ExpectedState => ("NabdError", None, INVALID),
    }
}

/// The answer of a JSON page when nabd could not be asked.
pub fn nabd_error_response(lang: Lang, error: &crate::nabd::NabdError) -> Response {
    let (class, state, msgid) = nabd_refusal(error);
    axum::Json(json!({
        "status": "error", "class": class, "state": state, "message": lang.t(msgid),
    }))
    .into_response()
}

/// A rendered template, in the language of the rabbit.
pub fn html(template: &impl Template, locale: &str) -> Result<Response, AppError> {
    let mut response = Html(template.render()?).into_response();
    if let Ok(language) = HeaderValue::from_str(&to_language(locale)) {
        response.headers_mut().insert(CONTENT_LANGUAGE, language);
    }
    Ok(response)
}

/// `{"status": "ok", …}`, the convention of nabweb's JSON views.
pub fn json_ok(mut data: Value) -> Response {
    if let Some(object) = data.as_object_mut() {
        object.insert("status".into(), "ok".into());
    }
    axum::Json(data).into_response()
}

/// `{"status": "error", "message": …}` with an HTTP error code.
pub fn json_error(status: StatusCode, message: &str) -> Response {
    let body = json!({"status": "error", "message": message});
    (status, axum::Json(body)).into_response()
}

fn moved_permanently(location: &'static str) -> Response {
    (StatusCode::MOVED_PERMANENTLY, [(LOCATION, location)]).into_response()
}

/// An unexpected failure (database…): logged, 500 for the client.
#[derive(Debug)]
pub struct AppError(anyhow::Error);

impl<E: Into<anyhow::Error>> From<E> for AppError {
    fn from(error: E) -> Self {
        AppError(error.into())
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        tracing::error!("{:#}", self.0);
        (StatusCode::INTERNAL_SERVER_ERROR, "Server error").into_response()
    }
}

/// Requests in progress and the time of the last one: nabweb-rs stops once
/// idle long enough (`crate::server`).
#[derive(Debug)]
pub struct Activity {
    in_progress: AtomicUsize,
    last: Mutex<Instant>,
}

impl Default for Activity {
    fn default() -> Self {
        Activity {
            in_progress: AtomicUsize::new(0),
            last: Mutex::new(Instant::now()),
        }
    }
}

impl Activity {
    fn touch(&self) {
        if let Ok(mut last) = self.last.lock() {
            *last = Instant::now();
        }
    }

    /// A request begins; it lasts until the guard is dropped, which may be
    /// after its answer, while its body is still being sent (a download).
    pub fn begin(self: &Arc<Self>) -> ActiveRequest {
        self.in_progress.fetch_add(1, Ordering::SeqCst);
        self.touch();
        ActiveRequest(Arc::clone(self))
    }

    /// Time since the last request, if none is in progress.
    pub fn idle_for(&self) -> Option<Duration> {
        if self.in_progress.load(Ordering::SeqCst) > 0 {
            return None;
        }
        self.last.lock().ok().map(|last| last.elapsed())
    }
}

/// A request in progress, until dropped (even when cancelled).
pub struct ActiveRequest(Arc<Activity>);

impl Drop for ActiveRequest {
    fn drop(&mut self) {
        self.0.in_progress.fetch_sub(1, Ordering::SeqCst);
        self.0.touch();
    }
}

/// Every request: activity, checks, security headers.
async fn guard(State(app): State<Arc<App>>, request: Request, next: Next) -> Response {
    let _active = app.activity.begin();
    let mut response = check(&app, request, next).await;
    let headers = response.headers_mut();
    // As Django (SecurityMiddleware, XFrameOptionsMiddleware).
    headers.insert(X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(REFERRER_POLICY, HeaderValue::from_static("same-origin"));
    headers.insert(
        HeaderName::from_static("cross-origin-opener-policy"),
        HeaderValue::from_static("same-origin"),
    );
    response
}

async fn check(app: &App, request: Request, next: Next) -> Response {
    let changes = !matches!(
        *request.method(),
        Method::GET | Method::HEAD | Method::OPTIONS | Method::TRACE
    );
    if changes && !same_origin(request.headers()) {
        return refusal(app, StatusCode::FORBIDDEN, "Origin checking failed.").await;
    }
    if PUBLIC_PATHS.contains(&request.uri().path()) {
        return next.run(request).await;
    }
    let now = jiff::Timestamp::now().as_second();
    let Some(session) = app.auth.session(request.headers(), now) else {
        // Pages, and the forms they post as browsers do (a session that
        // ended meanwhile), open on the login page; scripts get an error.
        return if wants_page(&request) {
            (StatusCode::SEE_OTHER, [(LOCATION, "/login")]).into_response()
        } else {
            refusal(app, StatusCode::UNAUTHORIZED, "Login required.").await
        };
    };
    let mut request = if changes {
        match csrf_checked(&app.auth, &session, request).await {
            Ok(request) => request,
            Err((status, msgid)) => return refusal(app, status, msgid).await,
        }
    } else {
        request
    };
    request.extensions_mut().insert(session);
    next.run(request).await
}

/// A request that changes something comes from a page of the rabbit: its
/// Origin, when the browser sends one, is the address of the rabbit.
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

/// A refusal of the middleware, `msgid` in the language of the rabbit.
async fn refusal(app: &App, status: StatusCode, msgid: &str) -> Response {
    json_error(status, page_lang(app).await.t(msgid))
}

/// Whether a browser asks for a page (or posts a form of one), rather
/// than a script for data.
fn wants_page(request: &Request) -> bool {
    let headers = request.headers();
    (request.method() == Method::GET || request.method() == Method::POST)
        && headers
            .get(ACCEPT)
            .and_then(|accept| accept.to_str().ok())
            .is_some_and(|accept| accept.contains("text/html"))
        && headers.get("x-requested-with").is_none()
}

/// The CSRF token of the session, as the pages send it: `X-CSRFToken`
/// header, or `csrfmiddlewaretoken` field of a form; else the status and
/// the msgid of the refusal.
async fn csrf_checked(
    auth: &Auth,
    session: &Session,
    request: Request,
) -> Result<Request, (StatusCode, &'static str)> {
    let refused = || (StatusCode::FORBIDDEN, "CSRF verification failed.");
    let header = request.headers().get(CSRF_HEADER);
    if let Some(token) = header.and_then(|token| token.to_str().ok()) {
        return if auth.csrf_valid(session, token) {
            Ok(request)
        } else {
            Err(refused())
        };
    }
    let is_form = request
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|kind| kind.to_str().ok())
        .is_some_and(|kind| kind.starts_with("application/x-www-form-urlencoded"));
    if !is_form {
        return Err(refused());
    }
    let (parts, body) = request.into_parts();
    let Ok(bytes) = axum::body::to_bytes(body, FORM_LIMIT).await else {
        return Err((StatusCode::PAYLOAD_TOO_LARGE, "Request too large."));
    };
    let valid = form_urlencoded::parse(&bytes)
        .any(|(key, value)| key == CSRF_FIELD && auth.csrf_valid(session, &value));
    if valid {
        Ok(Request::from_parts(parts, Body::from(bytes)))
    } else {
        Err(refused())
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::auth::tests::{PASSWORD, auth_with_password};
    use axum::http::header::{COOKIE, SET_COOKIE};
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    /// The application with a password, its own temporary directory as
    /// root, and no database.
    /// Every table the pages write, emptied before each test.
    const RESET: &str = "DELETE FROM nabd_config; DELETE FROM nabclockd_config; \
        DELETE FROM nab8balld_config; DELETE FROM nabsurprised_config; \
        DELETE FROM nabtaichid_config; DELETE FROM nabweatherd_config; \
        DELETE FROM nabairqualityd_config; DELETE FROM nabiftttd_config; \
        DELETE FROM nabradio_config; DELETE FROM nabwebhook_config; \
        DELETE FROM nabbirthdayd_config; DELETE FROM nabbirthdayd_birthday; \
        DELETE FROM nabmessagesd_config; DELETE FROM nabmessagesd_received; \
        DELETE FROM nabtelegramd_config; DELETE FROM nabtelegramd_account; \
        DELETE FROM nabmastodond_config;";

    pub struct TestApp {
        pub app: Arc<App>,
        /// The data directory, and the other files of the rabbit.
        pub directory: tempfile::TempDir,
        /// The password, apart from the data directory as on the rabbit
        /// (`/etc/pynab`).
        _secrets: tempfile::TempDir,
        /// Session cookie of the browser of the test.
        cookie: String,
    }

    impl TestApp {
        pub fn new(adjust: impl FnOnce(&mut Settings)) -> anyhow::Result<TestApp> {
            let directory = tempfile::tempdir()?;
            let secrets = tempfile::tempdir()?;
            let mut settings = Settings {
                data_dir: directory.path().to_owned(),
                password_file: secrets.path().join("password"),
                static_dir: directory.path().join("static"),
                database: "host=/nonexistent user=pynab dbname=pynab".into(),
                timezone_file: directory.path().join("timezone"),
                upgrade_log: directory.path().join("nabz-upgrade.log"),
                old_upgrade_log: directory.path().join("old-nabz-upgrade.log"),
                nabd: "127.0.0.1:9".into(),
                sudo: vec!["/nonexistent/sudo".into()],
                ..Settings::default()
            };
            adjust(&mut settings);
            let auth = auth_with_password(secrets.path())?;
            let cookie = auth.new_session(jiff::Timestamp::now().as_second())?;
            Ok(TestApp {
                app: Arc::new(App::new(settings, auth)),
                directory,
                _secrets: secrets,
                cookie,
            })
        }

        /// With the test database (`test-web.sh`), emptied of the
        /// settings the tests use.
        pub async fn with_database(adjust: impl FnOnce(&mut Settings)) -> anyhow::Result<TestApp> {
            let database = std::env::var("NABWEB_TEST_DATABASE")
                .map_err(|_| anyhow::anyhow!("NABWEB_TEST_DATABASE: run test-web.sh"))?;
            let test = TestApp::new(move |settings| {
                settings.database = database;
                adjust(settings);
            })?;
            let db = test.app.db.client().await?;
            db.batch_execute(RESET).await?;
            Ok(test)
        }

        pub async fn get(&self, uri: &str) -> anyhow::Result<Response> {
            self.send(self.request("GET", uri)?.body(Body::empty())?)
                .await
        }

        /// POST of a form, its token in the form as the cards send it.
        pub async fn post_form(
            &self,
            uri: &str,
            fields: &[(&str, &str)],
        ) -> anyhow::Result<Response> {
            let (cookie, token) = self.login()?;
            let mut form = form_urlencoded::Serializer::new(String::new());
            form.append_pair(CSRF_FIELD, &token);
            form.extend_pairs(fields);
            let request = Request::post(uri)
                .header(HOST, "lapin.local")
                .header(ORIGIN, "http://lapin.local")
                .header(COOKIE, cookie)
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(form.finish()))?;
            self.send(request).await
        }

        pub async fn send(&self, request: Request) -> anyhow::Result<Response> {
            Ok(router(Arc::clone(&self.app)).oneshot(request).await?)
        }

        /// Cookie and CSRF token of the logged-in browser of the test.
        pub fn login(&self) -> anyhow::Result<(String, String)> {
            let now = jiff::Timestamp::now().as_second();
            let headers = crate::auth::tests::with_cookie(&self.cookie)?;
            let session = self.app.auth.session(&headers, now);
            let session = session.ok_or_else(|| anyhow::anyhow!("no session"))?;
            Ok((
                format!("{}={}", crate::auth::SESSION_COOKIE, self.cookie),
                self.app.auth.csrf_token(&session),
            ))
        }

        /// A request of a logged-in browser of the rabbit.
        pub fn request(
            &self,
            method: &str,
            uri: &str,
        ) -> anyhow::Result<axum::http::request::Builder> {
            let (cookie, token) = self.login()?;
            Ok(Request::builder()
                .method(method)
                .uri(uri)
                .header(HOST, "lapin.local")
                .header(COOKIE, cookie)
                .header(CSRF_HEADER, token))
        }
    }

    pub async fn body_text(response: Response) -> anyhow::Result<String> {
        let bytes = response.into_body().collect().await?.to_bytes();
        Ok(String::from_utf8(bytes.to_vec())?)
    }

    pub async fn body_json(response: Response) -> anyhow::Result<Value> {
        Ok(serde_json::from_str(&body_text(response).await?)?)
    }

    #[tokio::test]
    async fn pages_need_a_login() -> anyhow::Result<()> {
        let test = TestApp::new(|_| {})?;
        let page = Request::get("/services/")
            .header(ACCEPT, "text/html,application/xhtml+xml")
            .body(Body::empty())?;
        let response = test.send(page).await?;
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(response.headers()[LOCATION], "/login");
        assert_eq!(response.headers()[X_FRAME_OPTIONS], "DENY");

        // A form posted by a browser whose session ended: the login page.
        let form = Request::post("/system-info/backup")
            .header(ACCEPT, "text/html,application/xhtml+xml")
            .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Body::from("password=x"))?;
        let response = test.send(form).await?;
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(response.headers()[LOCATION], "/login");
        // The same by a script of the pages: an error.
        let fetched = Request::post("/system-info/backup")
            .header(ACCEPT, "text/html")
            .header("x-requested-with", "XMLHttpRequest")
            .body(Body::empty())?;
        assert_eq!(test.send(fetched).await?.status(), StatusCode::UNAUTHORIZED);

        let script = Request::get("/nabz/volume").body(Body::empty())?;
        let response = test.send(script).await?;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(
            body_json(response).await?,
            json!({"status": "error", "message": "Connexion requise."})
        );
        let card = Request::get("/nabclockd/settings")
            .header(ACCEPT, "text/html")
            .header("x-requested-with", "XMLHttpRequest")
            .body(Body::empty())?;
        assert_eq!(test.send(card).await?.status(), StatusCode::UNAUTHORIZED);
        Ok(())
    }

    #[tokio::test]
    async fn csrf_and_origin() -> anyhow::Result<()> {
        let test = TestApp::new(|_| {})?;
        let (cookie, token) = test.login()?;
        let post = |origin: Option<&str>, token: Option<&str>, body: &str| {
            let mut request = Request::post("/nabclockd/rfid-data")
                .header(HOST, "lapin.local")
                .header(COOKIE, &cookie)
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded");
            if let Some(origin) = origin {
                request = request.header(ORIGIN, origin);
            }
            if let Some(token) = token {
                request = request.header(CSRF_HEADER, token);
            }
            request.body(Body::from(body.to_owned()))
        };
        // Token in the header, or in the form (field of Django).
        let response = test
            .send(post(
                Some("http://lapin.local"),
                Some(&token),
                "type=wakeup",
            )?)
            .await?;
        assert_eq!(body_json(response).await?, json!({"data": "\u{1}"}));
        let form = format!("csrfmiddlewaretoken={token}&type=wakeup");
        let response = test.send(post(None, None, &form)?).await?;
        assert_eq!(body_json(response).await?, json!({"data": "\u{1}"}));
        // Missing or wrong token, other site.
        let refused = [
            post(None, None, "type=wakeup")?,
            post(None, Some("forged"), "type=wakeup")?,
            post(None, None, "csrfmiddlewaretoken=forged&type=wakeup")?,
            post(Some("http://evil.example"), Some(&token), "type=wakeup")?,
            post(Some("null"), Some(&token), "type=wakeup")?,
        ];
        for request in refused {
            assert_eq!(test.send(request).await?.status(), StatusCode::FORBIDDEN);
        }
        Ok(())
    }

    #[tokio::test]
    async fn login_and_logout() -> anyhow::Result<()> {
        let test = TestApp::new(|_| {})?;
        let login = |password: &str| {
            Request::post("/login")
                .header(HOST, "lapin.local")
                .header(ORIGIN, "http://lapin.local")
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(format!("password={password}")))
        };
        let wrong = test.send(login("navets")?).await?;
        assert_eq!(wrong.status(), StatusCode::OK);
        assert!(wrong.headers().get(SET_COOKIE).is_none());
        // No database here: the page is in French, the default locale.
        assert!(body_text(wrong).await?.contains("Mot de passe incorrect."));

        let right = test.send(login(PASSWORD)?).await?;
        assert_eq!(right.status(), StatusCode::SEE_OTHER);
        assert_eq!(right.headers()[LOCATION], "/");
        let cookie = right.headers()[SET_COOKIE].to_str()?.to_owned();
        assert!(cookie.contains("HttpOnly; SameSite=Strict"), "{cookie}");
        let value = cookie.split(';').next().unwrap_or_default().to_owned();
        let headers = crate::auth::tests::with_cookie(
            value.split_once('=').map(|(_, v)| v).unwrap_or_default(),
        )?;
        assert!(
            test.app
                .auth
                .session(&headers, jiff::Timestamp::now().as_second())
                .is_some()
        );

        // From another site: refused before the password is checked.
        let cross = Request::post("/login")
            .header(HOST, "lapin.local")
            .header(ORIGIN, "http://evil.example")
            .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Body::from(format!("password={PASSWORD}")))?;
        assert_eq!(test.send(cross).await?.status(), StatusCode::FORBIDDEN);

        let logout = test.request("POST", "/logout")?.body(Body::empty())?;
        let response = test.send(logout).await?;
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert!(
            response.headers()[SET_COOKIE]
                .to_str()?
                .contains("Max-Age=0")
        );
        Ok(())
    }

    #[tokio::test]
    async fn login_page_after_a_new_password() -> anyhow::Result<()> {
        let test = TestApp::new(|_| {})?;
        let page = |uri: &str| Request::get(uri).body(Body::empty());
        let changed = body_text(test.send(page("/login?changed=true")?).await?).await?;
        assert!(
            changed.contains("Le mot de passe a été changé"),
            "{changed}"
        );
        let plain = body_text(test.send(page("/login")?).await?).await?;
        assert!(!plain.contains("Le mot de passe a été changé"), "{plain}");
        Ok(())
    }

    #[tokio::test]
    async fn login_page_without_password() -> anyhow::Result<()> {
        let test = TestApp::new(|_| {})?;
        std::fs::remove_file(&test.app.settings.password_file)?;
        let page = test
            .send(Request::get("/login").body(Body::empty())?)
            .await?;
        assert_eq!(page.status(), StatusCode::OK);
        assert!(body_text(page).await?.contains("nabweb-rs password"));
        Ok(())
    }

    #[tokio::test]
    async fn append_slash() -> anyhow::Result<()> {
        let test = TestApp::new(|_| {})?;
        let response = test
            .send(test.request("GET", "/services")?.body(Body::empty())?)
            .await?;
        assert_eq!(response.status(), StatusCode::MOVED_PERMANENTLY);
        assert_eq!(response.headers()[LOCATION], "/services/");
        Ok(())
    }

    #[test]
    fn activity() {
        let activity = Arc::new(Activity::default());
        {
            let _request = activity.begin();
            assert_eq!(activity.idle_for(), None);
        }
        assert!(
            activity
                .idle_for()
                .is_some_and(|idle| idle < Duration::from_secs(5))
        );
    }

    #[test]
    fn static_versions() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let file = directory.path().join("nabweb/nabz/nabz.css");
        std::fs::create_dir_all(file.parent().unwrap_or(directory.path()))?;
        std::fs::write(&file, "")?;
        let url = nabz_static(directory.path(), "nabweb/nabz/nabz.css");
        assert!(url.starts_with("/static/nabweb/nabz/nabz.css?v=1"), "{url}");
        assert_eq!(
            nabz_static(directory.path(), "nabweb/missing.css"),
            "/static/nabweb/missing.css?v=0"
        );
        Ok(())
    }
}
