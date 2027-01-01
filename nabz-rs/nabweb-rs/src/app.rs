//! The application: shared state, routes, and the checks every request goes
//! through (activity, login, Origin, CSRF, security headers).

use std::path::Path;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use askama::Template;
use axum::Router;
use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Request, State};
use axum::http::header::{
    ACCEPT, CONTENT_LANGUAGE, CONTENT_TYPE, HOST, LOCATION, ORIGIN, REFERRER_POLICY, SET_COOKIE,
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
    applis, automations, backup, birthdays, books, cadavres, census, choreographies, climate,
    clock, eightball, externes, frequency, gestures, help, home, librivox, login, mastodon,
    messages, micro, mqtt, nabblockly, nabz, offers, podcasts, presence, radio_directory, radios,
    restore, rfid, songs, speaker, ssh, ssh_access, system, system_update, tags, telegram, upgrade,
    warren, weather,
};
use nabweb_settings::Settings;
use nabweb_settings::address::LOCAL_SUFFIXES;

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
    /// True once the server stops: the open event streams (`/nabz/live`)
    /// end, so that the requests drain.
    pub stopping: tokio::sync::watch::Sender<bool>,
    /// The event streams of the Rabbit page (`nabz::LIVE_STREAMS`).
    pub live_streams: Arc<tokio::sync::Semaphore>,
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
    /// One archive to restore received at a time (System page).
    pub restores: tokio::sync::Mutex<()>,
    /// When the page last started a restoration (`/system-info/restore`).
    pub restore_start: upgrade::StartMark,
    /// When the page last started an update of the system
    /// (`/upgrade/system`).
    pub system_start: upgrade::StartMark,
    /// One change of the saved choreographies at a time (files and usages).
    pub choreographies: tokio::sync::Mutex<()>,
    /// One change of the remembered tags at a time.
    pub remembered_tags: tokio::sync::Mutex<()>,
    /// The address of the rabbit on the Internet, kept 10 minutes (System
    /// page, section State).
    pub internet_address: nabhttp::stun::Cache,
    /// The rain within the hour of the Weather card, kept a minute
    /// (`pages::weather`).
    pub rain: meteofrance::rain::Kept,
}

impl App {
    pub fn new(settings: Settings, auth: Auth) -> App {
        App {
            db: Database::new(&settings.database),
            nabd: Nabd::new(&settings.nabd),
            privileged: Privileged::new(&settings.sudo),
            activity: Arc::default(),
            stopping: tokio::sync::watch::Sender::new(false),
            live_streams: Arc::new(tokio::sync::Semaphore::new(nabz::LIVE_STREAMS)),
            sounds: nabz::SoundsCache::default(),
            http: crate::http::client(),
            releases: upgrade::ReleaseCache::default(),
            upgrade_start: upgrade::StartMark::default(),
            unit_actions: tokio::sync::Mutex::new(()),
            pending_install: std::sync::Mutex::new(None),
            verifying: tokio::sync::Semaphore::new(1),
            backups: Arc::new(tokio::sync::Semaphore::new(1)),
            restores: tokio::sync::Mutex::new(()),
            restore_start: upgrade::StartMark::default(),
            system_start: upgrade::StartMark::default(),
            choreographies: tokio::sync::Mutex::new(()),
            remembered_tags: tokio::sync::Mutex::new(()),
            internet_address: nabhttp::stun::Cache::default(),
            rain: meteofrance::rain::Kept::default(),
            settings,
            auth,
        }
    }

    /// The folder of the prepared voices (`nabvoices::VOICES_DIR`).
    pub fn voices_dir(&self) -> std::path::PathBuf {
        self.settings.data_dir.join(nabvoices::VOICES_DIR)
    }

    /// The folder of the voices of Piper, with which the rabbit makes its
    /// voices itself without a message server (`nabvoices::PIPER_DIR`).
    pub fn piper_dir(&self) -> std::path::PathBuf {
        self.settings.data_dir.join(nabvoices::PIPER_DIR)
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

    /// DietPi is still installing (the image of nabz): read at each call.
    pub fn installing(&self) -> bool {
        installing(&self.settings.install_stage)
    }

    /// What the base template needs.
    pub fn page(&self, locale: &str, session: &Session, path: &'static str) -> Page {
        Page {
            lang: Lang::of_locale(locale),
            path,
            csrf_token: self.auth.csrf_token(session),
            hostname: hostname(),
            statics: Statics::of(&self.settings.static_dir),
            installing: self.installing(),
            password_set: !self.auth.is_open(),
        }
    }
}

/// Whether DietPi is still installing, by the rule shared with nabd-rs and
/// the scripts of the image: its install stage (`stage_file`,
/// `Settings::install_stage`) is 2 once done, the file absent outside
/// DietPi; anything else (0 or 1 during its first run, 15 to 20 minutes
/// once the Wi-Fi is chosen) is an installation going on. Read at each
/// request (a small file): a page opened during the installation learns its
/// end without nabweb-rs restarting.
pub fn installing(stage_file: &Path) -> bool {
    std::fs::read_to_string(stage_file).is_ok_and(|stage| stage.trim() != "2")
}

/// GET `/install/status`: `{"status": "installing"}` or `{"status":
/// "done"}`, the words of `/upgrade/status`, for the banner of every page
/// (nabz.js), which says when the installation is over. Reads no database.
async fn install_status(State(app): State<Arc<App>>) -> Response {
    let status = if app.installing() {
        "installing"
    } else {
        "done"
    };
    axum::Json(serde_json::json!({ "status": status })).into_response()
}

pub fn router(app: Arc<App>) -> Router {
    Router::new()
        .route("/", get(home::index).post(home::save))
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
        .route("/history", get(|| async { moved_permanently("/history/") }))
        .route("/rfid/", get(rfid::page))
        .route("/rfid/read", post(rfid::read))
        .route("/rfid/write", post(rfid::write))
        // New in nabweb-rs: tags remembered by the rabbit (pynab #419).
        .route("/rfid/remember", post(rfid::remember))
        .route("/rfid/forget", post(rfid::forget))
        // New in nabz 1.16: a tag shared in the warren, received and sent.
        .route("/rfid/offers/accept", post(offers::accept))
        .route("/rfid/offers/decline", post(offers::decline))
        .route("/rfid/share", post(offers::share).get(offers::share_state))
        .route("/system-info/", get(system::page))
        .route("/system-info/password", post(system::change_password))
        .route("/system-info/ssh-password", post(ssh_access::set_password))
        .route("/system-info/ssh-key", post(ssh_access::add_key))
        .route("/system-info/ssh-key/remove", post(ssh_access::remove_key))
        // New in nabz 1.4: the backup, downloaded (nabzctl backup -).
        .route("/system-info/backup", post(backup::download))
        .route("/system-info/test/{test}", post(system::hardware_test))
        .route("/system-info/shutdown/{mode}", post(system::shutdown))
        // New in nabz 1.11: the hand-over (Wi-Fi forgotten, then shutdown).
        .route("/system-info/hand-over", post(system::hand_over))
        // New in nabz 1.20: the count of the rabbits, its answer.
        .route("/system-info/census", get(census::card).post(census::save))
        // New in nabz 1.21: the address on the Internet (STUN), a card.
        .route(
            "/system-info/internet-address",
            get(system::internet_address),
        )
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
        .route("/install/status", get(install_status))
        .route("/upgrade/checknow", post(upgrade::check_now))
        .route("/upgrade/now", get(upgrade::progress).post(upgrade::start))
        .route(
            "/upgrade/system",
            get(system_update::progress).post(system_update::start),
        )
        .route("/system-info/restore", post(restore::upload))
        .route("/system-info/restore/now", get(restore::progress))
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
        .route("/history/", get(help::history))
        .route("/login", get(login::page).post(login::login))
        .route("/logout", post(login::logout))
        .route("/nabz/state", get(nabz::state))
        .route("/nabz/live", get(nabz::live))
        .route("/nabz/sleep", post(nabz::sleep))
        .route("/nabz/stop", post(nabz::stop))
        .route("/nabz/volume", get(nabz::volume).post(nabz::set_volume))
        .route("/nabz/tone", get(nabz::tone).post(nabz::set_tone))
        .route("/nabz/sounds", get(nabz::sounds))
        .route("/nabz/sounds/play", post(nabz::play))
        .route("/nabz/shutdown", get(nabz::shutdown))
        // New in 1.12: what the gestures of the accelerometer do.
        .route(
            "/nabd/gestures",
            get(gestures::settings).post(gestures::save),
        )
        // New in 1.12: the room (the temperature sensor of the board).
        .route(
            "/nabd/climate",
            get(climate::settings)
                .post(climate::save)
                .put(climate::say_now),
        )
        .route(
            "/nabclockd/settings",
            get(clock::settings).post(clock::save).put(clock::say_now),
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
        // New in nabz: « What's this song? » (experimental).
        .route("/nabsongd/settings", get(songs::settings).post(songs::save))
        // New in 1.25: the exquisite corpses.
        .route(
            "/nabcadavred/settings",
            get(cadavres::settings).post(cadavres::save),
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
        // New in 1.10.1: the radios, a list of their own, and their tags.
        .route(
            "/nabradio/settings",
            get(radios::settings).post(radios::save),
        )
        .route("/nabradio/play", post(radios::play))
        // New in 1.16: the page Find a radio, the directory of the radios of
        // the world copied by nabz.
        .route(
            "/nabradio/directory",
            get(|| async { moved_permanently("/nabradio/directory/") }),
        )
        .route("/nabradio/directory/", get(radio_directory::page))
        .route("/nabradio/directory/listen", post(radio_directory::listen))
        .route("/nabradio/directory/add", post(radio_directory::add))
        .route("/nabradio/directory/update", post(radio_directory::update))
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
        // New in nabz 1.13: the audio books of LibriVox, their page and their tags.
        .route(
            "/nablibrivox/settings",
            get(librivox::settings).post(librivox::save),
        )
        .route(
            "/nablibrivox",
            get(|| async { moved_permanently("/nablibrivox/") }),
        )
        .route("/nablibrivox/", get(librivox::page))
        .route("/nablibrivox/add", post(librivox::add))
        .route("/nablibrivox/remove", post(librivox::remove))
        .route("/nablibrivox/restart", post(librivox::restart))
        .route("/nablibrivox/listen", post(librivox::listen))
        .route(
            "/nablibrivox/rfid-data",
            get(librivox::rfid_data).post(librivox::rfid_serialize),
        )
        // New in nabz: Welcome home (presence by Bluetooth).
        .route(
            "/nabpresenced/settings",
            get(presence::settings).post(presence::save),
        )
        // New in 1.15: the Bluetooth speaker.
        .route(
            "/nabspeaker/settings",
            get(speaker::settings).post(speaker::act),
        )
        // New in nabz: the warren (families of rabbits through Nostr).
        .route(
            "/nabwarrend/settings",
            get(warren::settings).post(warren::save),
        )
        // New in nabweb-rs: MQTT and Home Assistant.
        .route("/nabmqttd/settings", get(mqtt::settings).post(mqtt::save))
        // New in nabz 1.15: the automations (webhook, HTTP address).
        .route(
            "/nabautomationsd/settings",
            get(automations::settings).post(automations::save),
        )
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
    /// DietPi's first run is not over: the pages say so.
    pub installing: bool,
    /// A password protects the interface (else no Log out).
    pub password_set: bool,
}

impl Page {
    /// Whether the item `item` of the menu is the page shown: the
    /// Microphone page belongs to System, the Audio books and Find a radio
    /// to Services, the animations to Help.
    pub fn is_current(&self, item: &str) -> bool {
        self.path == item
            || (item == "/system-info/" && self.path == "/micro/")
            || (item == "/services/"
                && matches!(self.path, "/nablibrivox/" | "/nabradio/directory/"))
            || (item == "/help/" && self.path.starts_with("/help/"))
    }
}

/// The URLs of the static files of every page, versioned (`nabz_static`).
pub struct Statics {
    pub css: String,
    pub psyche_css: String,
    pub vt323_css: String,
    pub aqua_css: String,
    pub js: String,
    /// The images of the rabbit (rabbit.html): its body and its sheet of ear views.
    pub rabbit: String,
    pub ears: String,
}

impl Statics {
    pub fn of(static_dir: &std::path::Path) -> Statics {
        Statics {
            css: nabz_static(static_dir, "nabweb/nabz/nabz.css"),
            psyche_css: nabz_static(static_dir, "nabweb/nabz/nabz-psyche.css"),
            vt323_css: nabz_static(static_dir, "nabweb/nabz/nabz-vt323.css"),
            aqua_css: nabz_static(static_dir, "nabweb/nabz/nabz-aqua.css"),
            js: nabz_static(static_dir, "nabweb/nabz/nabz.js"),
            rabbit: nabz_static(static_dir, "nabweb/nabz/rabbit.webp"),
            ears: nabz_static(static_dir, "nabweb/nabz/ears.webp"),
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
pub const REFUSED: &str = "The rabbit refused the request. Try again in a moment.";
pub const INVALID: &str = "The rabbit gave an answer that cannot be read. Try again; if it happens again, restart it (System page).";
pub const NOT_RUNNING: &str = "The rabbit is not responding. Wait a minute and try again; if it happens again, unplug the rabbit and plug it back in.";
pub const TIMED_OUT: &str = "The rabbit took too long to answer. Try again in a moment; if it happens again, restart it (System page).";
pub const CLOSED: &str = "The rabbit cut the exchange short. Try again in a moment; if it happens again, restart it (System page).";

/// Why nabd could not be asked, as the pages say it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NabdRefusal {
    /// The class for the scripts (`StateError`: the rabbit is not idle).
    pub class: &'static str,
    /// The state of a rabbit that is not idle.
    pub state: Option<String>,
    /// The msgid shown, in everyday words.
    pub msgid: &'static str,
}

impl NabdRefusal {
    /// The refusal of `error`, nothing more: for what only shows a state
    /// (the Rabbit page, at each display), not for an action that failed.
    pub fn of(error: &crate::nabd::NabdError) -> NabdRefusal {
        use crate::nabd::NabdError;
        let (class, msgid) = match error {
            NabdError::Busy(state) if state == "asleep" => ("StateError", ASLEEP),
            NabdError::Busy(_) => ("StateError", BUSY),
            NabdError::NotRunning => ("NabdError", NOT_RUNNING),
            NabdError::Unresponsive | NabdError::Timeout(_) => ("NabdError", TIMED_OUT),
            NabdError::Closed => ("NabdError", CLOSED),
            NabdError::InvalidPacket | NabdError::ExpectedState => ("NabdError", INVALID),
        };
        let state = match error {
            NabdError::Busy(state) => Some(state.clone()),
            _ => None,
        };
        NabdRefusal {
            class,
            state,
            msgid,
        }
    }

    /// The refusal of an action that failed: the error itself goes to the
    /// journal, for those who help (not a rabbit merely busy).
    pub fn logged(error: &crate::nabd::NabdError) -> NabdRefusal {
        if !matches!(error, crate::nabd::NabdError::Busy(_)) {
            tracing::info!(%error, "nabd could not be asked");
        }
        NabdRefusal::of(error)
    }

    /// `{"status": "error", "class": …, "state": …, "message": …}`.
    pub fn json(&self, lang: Lang) -> Value {
        json!({
            "status": "error", "class": self.class, "state": self.state,
            "message": lang.t(self.msgid),
        })
    }
}

/// An action asked "now" (Tai chi, the weather…) while the rabbit sleeps:
/// refused, with what to do. nabd would keep it a minute (the `expiration`
/// of the services), then drop it without a word, while the page said it
/// was on its way. A state that cannot be read: not refused, the service
/// tries as before.
pub async fn refused_asleep(app: &App) -> Option<Response> {
    let state = app.nabd.state().await.ok()?;
    if state != "asleep" {
        return None;
    }
    Some(json_error(
        StatusCode::CONFLICT,
        page_lang(app).await.t(ASLEEP),
    ))
}

/// What [`play_now`] plays: a radio has words of its own, for its wait and
/// for its failures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sound {
    Radio,
    /// A sound, the hour, the temperature of the room…
    Other,
}

/// Said when the rabbit plays something else first ([`play_now`]).
pub const WAITS: &str = "The rabbit finishes what it is playing first.";
/// The same, for a radio.
pub const RADIO_WAITS: &str = "The rabbit finishes what it is playing, then starts the radio. If a radio is already playing, press its head to stop it.";

/// Has the rabbit play `packet` now (`nabd::Nabd::play`): no answer within
/// `wait`, it is playing, and the page gets `played` (`status` added); the
/// rabbit busy, the packet waits for its turn, and `played` gets a `done`
/// too, in words, for the toast of the button. Stopped before the end
/// (`canceled`: another radio, a press on its head, bedtime), it did play,
/// the same ([`nabclient::curl::radio_outcome`]). A radio that curl could
/// not open, why in words (`pages::radios::curl_failure`); another refusal
/// in everyday words; nabd not reached, too (502). The rabbit asleep is
/// checked before, if need be ([`refused_asleep`]).
pub async fn play_now(
    app: &App,
    packet: Value,
    wait: Duration,
    mut played: Value,
    sound: Sound,
) -> Response {
    use nabclient::curl::RadioOutcome;
    let answer = match app.nabd.play(packet, wait).await {
        Ok(nabclient::Played::Answered(answer)) => answer,
        Ok(nabclient::Played::Playing) => return json_ok(played),
        Ok(nabclient::Played::Waiting) => {
            let waits = match sound {
                Sound::Radio => RADIO_WAITS,
                Sound::Other => WAITS,
            };
            played["done"] = page_lang(app).await.t(waits).into();
            return json_ok(played);
        }
        Err(error) => {
            let message = NabdRefusal::logged(&error).msgid;
            return json_error(StatusCode::BAD_GATEWAY, page_lang(app).await.t(message));
        }
    };
    let outcome = nabclient::curl::radio_outcome(&answer);
    if matches!(outcome, RadioOutcome::Plays | RadioOutcome::Stopped) {
        return json_ok(played);
    }
    tracing::warn!(%answer, "refused by nabd");
    let lang = page_lang(app).await;
    let message = match (outcome, sound) {
        (RadioOutcome::Curl(code), Sound::Radio) => crate::pages::radios::curl_failure(lang, code),
        _ => lang.t(REFUSED).to_owned(),
    };
    json_error(StatusCode::BAD_GATEWAY, &message)
}

/// Why an action could not be asked to nabd, in everyday words (see
/// `NabdRefusal::json`), the error written to the journal.
pub fn nabd_failure(lang: Lang, error: &crate::nabd::NabdError) -> Value {
    NabdRefusal::logged(error).json(lang)
}

/// The answer of a JSON page when nabd could not be asked: `nabd_failure`.
pub fn nabd_error_response(lang: Lang, error: &crate::nabd::NabdError) -> Response {
    axum::Json(nabd_failure(lang, error)).into_response()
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

/// The row of a request of a page (its field `id`), or None.
pub fn form_id(form: &std::collections::HashMap<String, String>) -> Option<i32> {
    form.get("id").and_then(|id| id.trim().parse().ok())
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
    let host = request
        .headers()
        .get(HOST)
        .and_then(|host| host.to_str().ok());
    if !host.is_some_and(|host| host_allowed(host, &system_name())) {
        return refusal(
            app,
            StatusCode::BAD_REQUEST,
            "Unknown address: open the interface at the name of the rabbit (ending in .local) or at its IP address.",
        )
        .await;
    }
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
    // The open interface (no password): a session for every visitor, its
    // cookie set on the answer.
    let Some((session, new_cookie)) = app.auth.session_or_open(request.headers(), now) else {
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
    let mut response = next.run(request).await;
    if let Some(cookie) = new_cookie
        && let Ok(value) = HeaderValue::from_str(&crate::auth::session_cookie(&cookie))
    {
        response.headers_mut().append(SET_COOKIE, value);
    }
    response
}

/// The name of the system, as the `Host` of a request may give it (the
/// tests speak to "lapin.local").
fn system_name() -> String {
    if cfg!(test) {
        "lapin".to_owned()
    } else {
        hostname()
    }
}

/// The short name that nabz-wifi publishes beside the own name of the
/// rabbit, while no other machine has it (nabz-wifi/src/alias.rs, the same
/// name).
const SHORT_NAME: &str = "nabaztag.local";

/// Whether the `Host` of a request names this rabbit: an IP address,
/// `localhost`, its name alone or followed by a local suffix (lapin.local,
/// lapin.lan…), its short name ([`SHORT_NAME`]), with a port or not. Any other name is refused: a page of
/// another site whose name was made to point at the rabbit (DNS rebinding)
/// cannot use the interface.
fn host_allowed(host: &str, system: &str) -> bool {
    if let Some(bracketed) = host.strip_prefix('[') {
        return bracketed.split_once(']').is_some_and(|(address, port)| {
            address.parse::<std::net::Ipv6Addr>().is_ok()
                && (port.is_empty() || port.starts_with(':'))
        });
    }
    let name = host.rsplit_once(':').map_or(host, |(name, _)| name);
    let name = name.strip_suffix('.').unwrap_or(name).to_ascii_lowercase();
    let system = system.to_ascii_lowercase();
    let own_name = !system.is_empty()
        && name.strip_prefix(system.as_str()).is_some_and(|rest| {
            rest.is_empty()
                || rest
                    .strip_prefix('.')
                    .is_some_and(|suffix| LOCAL_SUFFIXES.contains(&suffix))
        });
    own_name
        || name == SHORT_NAME
        || name == "localhost"
        || name.parse::<std::net::Ipv4Addr>().is_ok()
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
        DELETE FROM nabmastodond_config; \
        DELETE FROM nabsongd_config; DELETE FROM nabsongd_song; \
        DELETE FROM nabcadavred_config; DELETE FROM nabcadavred_name; \
        DELETE FROM nabcadavred_phrase; \
        DELETE FROM nabradio_station; DELETE FROM nabd_gesture; \
        DELETE FROM nabd_climate_reading; DELETE FROM nabd_climate; \
        INSERT INTO nabd_climate (id) VALUES (1); \
        DELETE FROM nablibrivox_config; DELETE FROM nablibrivox_library; \
        DELETE FROM nablibrivox_book; \
        DELETE FROM nabd_gesture_tuning; INSERT INTO nabd_gesture_tuning (id) VALUES (1); \
        DELETE FROM nabclockd_chime; INSERT INTO nabclockd_chime (id) VALUES (1); \
        DELETE FROM nabbirthdayd_rabbit_day; INSERT INTO nabbirthdayd_rabbit_day (id) VALUES (1); \
        DELETE FROM nabz_census; INSERT INTO nabz_census (id) VALUES (1); \
        DELETE FROM nabautomationsd_config; \
        DELETE FROM nabradio_directory; DELETE FROM nabradio_directory_config;";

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
                upgrade_failure: directory.path().join("nabz-upgrade-echec"),
                system_tool: directory.path().join("nabz-systeme"),
                system_log: directory.path().join("nabz-systeme.log"),
                system_failure: directory.path().join("nabz-systeme-echec"),
                restore_upload: directory.path().join("restauration/envoi.tar.gz"),
                restore_log: directory.path().join("nabz-restore.log"),
                install_stage: directory.path().join(".install_stage"),
                nabd: "127.0.0.1:9".into(),
                // Never the real Météo-France: a closed port answers at once.
                meteofrance_url: "http://127.0.0.1:9".into(),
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

        /// With a database of the cards, `nabweb_cards`, on the
        /// PostgreSQL of `test-web.sh`: made once, migrated as on a rabbit
        /// (the defaults of the settings are in the database), emptied of
        /// the settings the tests use.
        pub async fn with_database(adjust: impl FnOnce(&mut Settings)) -> anyhow::Result<TestApp> {
            let base = std::env::var("NABWEB_TEST_DATABASE")
                .map_err(|_| anyhow::anyhow!("NABWEB_TEST_DATABASE: run test-web.sh"))?;
            let (admin, connection) = tokio_postgres::connect(&base, tokio_postgres::NoTls).await?;
            tokio::spawn(connection);
            let exists = admin
                .query_opt(
                    "SELECT 1 FROM pg_database WHERE datname = 'nabweb_cards'",
                    &[],
                )
                .await?
                .is_some();
            if !exists {
                admin.batch_execute("CREATE DATABASE nabweb_cards").await?;
            }
            let database = format!("{base} dbname=nabweb_cards");
            let (mut db, connection) =
                tokio_postgres::connect(&database, tokio_postgres::NoTls).await?;
            tokio::spawn(connection);
            crate::migrate::migrate(&mut db).await?;
            db.batch_execute(RESET).await?;
            TestApp::new(move |settings| {
                settings.database = database;
                adjust(settings);
            })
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

        /// Sends `request`, as a browser would, with a `Host` (the rabbit's
        /// name, "lapin.local") if it has none.
        pub async fn send(&self, mut request: Request) -> anyhow::Result<Response> {
            request
                .headers_mut()
                .entry(HOST)
                .or_insert(HeaderValue::from_static("lapin.local"));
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
        // Open, as in pynab: no login page, the interface itself (a page
        // that needs no database).
        assert_eq!(page.status(), StatusCode::SEE_OTHER);
        assert_eq!(page.headers()[LOCATION], "/");
        let home = test
            .send(
                Request::get("/system-info/")
                    .header(axum::http::header::HOST, "lapin.local")
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(home.status(), StatusCode::OK);
        assert!(home.headers().contains_key(SET_COOKIE));
        Ok(())
    }

    /// Why nabd could not be asked: a sleeping rabbit apart from a busy
    /// one, the state kept for the scripts; one JSON for every page.
    #[test]
    fn nabd_refusals() {
        use crate::nabd::NabdError;
        let asleep = NabdRefusal::of(&NabdError::Busy("asleep".to_owned()));
        assert_eq!(
            asleep,
            NabdRefusal {
                class: "StateError",
                state: Some("asleep".to_owned()),
                msgid: ASLEEP,
            }
        );
        assert_eq!(
            NabdRefusal::of(&NabdError::Busy("playing".to_owned())).msgid,
            BUSY
        );
        let timeout = NabdError::Timeout("response".to_owned());
        assert_eq!(NabdRefusal::logged(&timeout), NabdRefusal::of(&timeout));
        for (error, msgid) in [
            (NabdError::NotRunning, NOT_RUNNING),
            (NabdError::Unresponsive, TIMED_OUT),
            (timeout, TIMED_OUT),
            (NabdError::Closed, CLOSED),
            (NabdError::InvalidPacket, INVALID),
            (NabdError::ExpectedState, INVALID),
        ] {
            let refusal = NabdRefusal::of(&error);
            assert_eq!(
                (refusal.class, refusal.state, refusal.msgid),
                ("NabdError", None, msgid)
            );
        }
        let english = Lang::of_locale("en_US");
        assert_eq!(
            nabd_failure(english, &NabdError::Busy("asleep".to_owned())),
            json!({"status": "error", "class": "StateError", "state": "asleep", "message": ASLEEP})
        );
    }

    /// The same rule as nabd-rs and the image: 2 or no file, done.
    #[test]
    fn dietpi_installing() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let stage = directory.path().join(".install_stage");
        assert!(!installing(&stage));
        for (content, expected) in [("2\n", false), ("0\n", true), ("1", true), ("-1\n", true)] {
            std::fs::write(&stage, content)?;
            assert_eq!(installing(&stage), expected, "{content:?}");
        }
        Ok(())
    }

    #[tokio::test]
    async fn install_status_words() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let stage = directory.path().join(".install_stage");
        let test = TestApp::new({
            let stage = stage.clone();
            move |settings| settings.install_stage = stage
        })?;
        assert_eq!(
            body_json(test.get("/install/status").await?).await?["status"],
            "done"
        );
        std::fs::write(&stage, "1\n")?;
        assert_eq!(
            body_json(test.get("/install/status").await?).await?["status"],
            "installing"
        );
        Ok(())
    }

    #[test]
    fn hosts_of_the_rabbit() {
        for host in [
            "lapin.local",
            "lapin.local:80",
            "LAPIN.Local",
            "lapin.local.",
            "lapin",
            "lapin.lan",
            "lapin.home",
            "lapin.home.arpa",
            "localhost:8000",
            "192.0.2.20",
            "192.0.2.20:80",
            "[fe80::1]",
            "[::1]:80",
            "nabaztag.local",
            "Nabaztag.local.:80",
        ] {
            assert!(host_allowed(host, "lapin"), "{host}");
        }
        for host in [
            "evil.example",
            "lapin.evil.example",
            "lapin.local.evil.example",
            "lapinou.local",
            "lapin.vpn",
            "lapin.lan.evil.example",
            "nabaztag.local.evil.example",
            "nabaztag.lan",
            "nabaztag",
            "",
            "[fe80::1",
            "[evil]",
            "[::1]x",
        ] {
            assert!(!host_allowed(host, "lapin"), "{host}");
        }
        // No system name: only addresses and localhost.
        assert!(!host_allowed(".local", ""));
        assert!(host_allowed("198.51.100.2", ""));
    }

    /// DNS rebinding: a page of another site whose name points at the
    /// rabbit is refused, even the public pages; no Host is refused too.
    #[tokio::test]
    async fn other_hosts_refused() -> anyhow::Result<()> {
        let test = TestApp::new(|_| {})?;
        for host in ["evil.example", "lapin.evil.example:80"] {
            let request = Request::get("/login")
                .header(HOST, host)
                .body(Body::empty())?;
            let response = test.send(request).await?;
            assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{host}");
            let text = body_text(response).await?;
            assert!(text.contains("Adresse inconnue"), "{text}");
        }
        let without = router(Arc::clone(&test.app))
            .oneshot(Request::get("/login").body(Body::empty())?)
            .await?;
        assert_eq!(without.status(), StatusCode::BAD_REQUEST);
        let login = test
            .send(Request::get("/login").body(Body::empty())?)
            .await?;
        assert_eq!(login.status(), StatusCode::OK);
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
