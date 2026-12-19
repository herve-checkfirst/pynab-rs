//! The captive portal (axum), served on 10.41.0.1:80 in access point mode
//! only.
//!
//! Every request whose host is not the portal, and every unknown path
//! (`/generate_204` of Android, `/hotspot-detect.html` of Apple,
//! `/connecttest.txt` of Windows…), is redirected to `http://10.41.0.1/`:
//! the phone sees that it is behind a portal and opens it by itself.
//!
//! The portal does not touch the network: it hands the requests to the state
//! machine (`Request`) and shows what it publishes (`View`).

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use askama::Template;
use axum::extract::{DefaultBodyLimit, Request as HttpRequest, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use hyper::body::Incoming;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::{TokioIo, TokioTimer};
use serde::Deserialize;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinSet;
use tokio::time::Instant;
use tower::ServiceExt;

use crate::i18n::{FormError, Lang, Texts};
use crate::network::{ClientProfile, Failure, Psk, Ssid, VisibleNetwork};
use crate::nm::HOTSPOT_ADDRESS;

/// Written by nabz-attente-reseau (first boot of the image of nabz) when the
/// network chosen has no internet and was forgotten: its name, said on the
/// portal until it is removed (the internet reached).
pub const NO_INTERNET: &str = "/run/nabz-sans-internet";
/// Longest name read from [`NO_INTERNET`].
const NO_INTERNET_NAME_MAX: usize = 64;

/// The line said on the portal from the content of [`NO_INTERNET`], if the
/// file exists: its first line, at most [`NO_INTERNET_NAME_MAX`]
/// characters (pure: tested without the file).
fn no_internet_line(lang: Lang, marker: Option<&str>) -> Option<String> {
    let name: String = marker?
        .lines()
        .next()
        .unwrap_or_default()
        .trim()
        .chars()
        .take(NO_INTERNET_NAME_MAX)
        .collect();
    Some(lang.no_internet(&name))
}

/// What the state machine publishes for the pages.
#[derive(Debug)]
pub struct View {
    /// The networks seen by the last scan.
    pub networks: Vec<VisibleNetwork>,
    /// The last failed attempt from the portal.
    pub failure: Option<(Ssid, Failure)>,
    /// The last rescan was refused (access point mode).
    pub scan_refused: bool,
    /// Last request to the portal: someone is using it.
    pub last_request: Instant,
}

/// What the portal asks of the state machine.
#[derive(Debug)]
pub enum Request {
    Join(ClientProfile),
    /// Scan again; the answer says when it is done.
    Rescan(oneshot::Sender<()>),
}

/// The side of the portal shared by the pages and the state machine.
#[derive(Debug, Clone)]
pub struct Shared {
    view: Arc<Mutex<View>>,
    requests: mpsc::Sender<Request>,
    ap_name: Arc<str>,
}

impl Shared {
    /// The shared side and the receiver of the requests, for the state
    /// machine.
    pub fn new(ap_name: &str) -> (Shared, mpsc::Receiver<Request>) {
        let (requests, receiver) = mpsc::channel(4);
        let view = View {
            networks: Vec::new(),
            failure: None,
            scan_refused: false,
            last_request: Instant::now(),
        };
        let shared = Shared {
            view: Arc::new(Mutex::new(view)),
            requests,
            ap_name: ap_name.into(),
        };
        (shared, receiver)
    }

    /// The view (a panic elsewhere does not lock the portal out).
    pub fn view(&self) -> MutexGuard<'_, View> {
        self.view.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Hands a request to the state machine (never waits: a full queue means
    /// one is already on its way).
    pub fn request(&self, request: Request) -> Result<(), mpsc::error::TrySendError<Request>> {
        self.requests.try_send(request)
    }
}

/// Longest wait for the requests in progress when the portal closes.
pub const SHUTDOWN_WAIT: Duration = Duration::from_secs(5);
/// Most connections served at once; beyond, new ones are closed.
pub const MAX_CONNECTIONS: usize = 16;
/// Longest wait for the headers of a request.
const HEADER_WAIT: Duration = Duration::from_secs(10);
/// Longest connection (one request).
const CONNECTION_WAIT: Duration = Duration::from_secs(30);
/// Longest form accepted (a network name, a password).
const BODY_LIMIT: usize = 4096;
/// Longest wait for a rescan asked from the portal.
const RESCAN_WAIT: Duration = Duration::from_secs(15);

/// Serves `app` on `listener` until `stop`: one request per connection (no
/// keep-alive, so that no connection outlives the portal), `MAX_CONNECTIONS`
/// at once, each bounded in time; then up to `SHUTDOWN_WAIT` for the
/// requests in progress.
pub async fn serve(listener: TcpListener, app: Router, mut stop: oneshot::Receiver<()>) {
    let mut connections = JoinSet::new();
    loop {
        tokio::select! {
            _ = &mut stop => break,
            accepted = listener.accept() => match accepted {
                Ok((stream, _)) if connections.len() < MAX_CONNECTIONS => {
                    connections.spawn(serve_connection(stream, app.clone()));
                }
                Ok((stream, _)) => {
                    tracing::debug!("portal busy, connection closed");
                    drop(stream);
                }
                Err(error) => {
                    // Out of file descriptors, for instance.
                    tracing::warn!(%error, "portal connection refused");
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            },
            Some(_) = connections.join_next(), if !connections.is_empty() => {}
        }
    }
    drop(listener);
    let drain = async { while connections.join_next().await.is_some() {} };
    if tokio::time::timeout(SHUTDOWN_WAIT, drain).await.is_err() {
        connections.abort_all();
    }
}

async fn serve_connection(stream: TcpStream, app: Router) {
    let service = service_fn(move |request: hyper::Request<Incoming>| app.clone().oneshot(request));
    let connection = http1::Builder::new()
        .keep_alive(false)
        .timer(TokioTimer::new())
        .header_read_timeout(HEADER_WAIT)
        .serve_connection(TokioIo::new(stream), service);
    match tokio::time::timeout(CONNECTION_WAIT, connection).await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => tracing::debug!(%error, "portal connection"),
        Err(_) => tracing::debug!("portal connection too long"),
    }
}

/// The routes of the portal, behind `portal_only`.
pub fn router(shared: Shared) -> Router {
    Router::new()
        .route("/", get(index))
        .route("/connect", post(connect))
        .route("/rescan", post(rescan))
        .fallback(redirect)
        .layer(middleware::from_fn_with_state(shared.clone(), portal_only))
        .layer(DefaultBodyLimit::max(BODY_LIMIT))
        .with_state(shared)
}

/// The request is for the portal itself: `Host: 10.41.0.1` or the name of
/// the access point (`Nabaztag-664`, `nabaztag-664.local`), any port.
pub fn is_portal_host(headers: &HeaderMap, ap_name: &str) -> bool {
    let host = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    let name = host.rsplit_once(':').map_or(host, |(name, _)| name);
    let name = name.strip_suffix(".local").unwrap_or(name);
    name == HOTSPOT_ADDRESS || name.eq_ignore_ascii_case(ap_name)
}

/// The guard of every route: a request for another host is redirected to the
/// portal (captive portal detection).
async fn portal_only(State(shared): State<Shared>, request: HttpRequest, next: Next) -> Response {
    if !is_portal_host(request.headers(), &shared.ap_name) {
        return redirect().await;
    }
    next.run(request).await
}

/// A page of the portal is used: the known networks are not tried again
/// meanwhile. Not the redirections: phones probe on their own.
fn touch(shared: &Shared) {
    shared.view().last_request = Instant::now();
}

fn lang(headers: &HeaderMap) -> Lang {
    Lang::choose(
        headers
            .get(header::ACCEPT_LANGUAGE)
            .and_then(|value| value.to_str().ok()),
    )
}

/// To the portal, for the captive portal detection of phones.
async fn redirect() -> Response {
    (
        StatusCode::FOUND,
        [
            (header::LOCATION, format!("http://{HOTSPOT_ADDRESS}/")),
            (header::CACHE_CONTROL, "no-store".to_owned()),
        ],
        "",
    )
        .into_response()
}

async fn index(State(shared): State<Shared>, headers: HeaderMap) -> Response {
    touch(&shared);
    page(&shared, lang(&headers), None, "", "")
}

/// The fields of the form; the network checked is its SSID in hexadecimal.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct ConnectForm {
    pub network: String,
    pub hidden: String,
    pub password: String,
}

/// The profile asked for by the form. A network of the list is secured or
/// not as seen by the scan; a hidden one (typed by hand) is secured when a
/// password is given.
pub fn validate(
    form: &ConnectForm,
    networks: &[VisibleNetwork],
) -> Result<ClientProfile, FormError> {
    let typed = form.hidden.trim();
    let (ssid, listed) = if !typed.is_empty() {
        if typed.chars().any(char::is_control) {
            return Err(FormError::InvalidSsid);
        }
        let ssid = Ssid::new(typed.as_bytes().to_vec()).ok_or(FormError::InvalidSsid)?;
        (ssid, None)
    } else if !form.network.is_empty() {
        let ssid = Ssid::from_hex(&form.network).ok_or(FormError::InvalidSsid)?;
        let listed = networks.iter().find(|network| network.ssid == ssid);
        (ssid, listed)
    } else {
        return Err(FormError::NoNetwork);
    };
    let psk = match listed {
        // Without a password: one typed anyway is not used.
        Some(network) if !network.secured => None,
        Some(_) if form.password.is_empty() => return Err(FormError::PasswordRequired),
        _ if form.password.is_empty() => None,
        _ => Some(Psk::parse(&form.password).map_err(FormError::Password)?),
    };
    Ok(ClientProfile {
        ssid,
        psk,
        hidden: !typed.is_empty(),
    })
}

async fn connect(
    State(shared): State<Shared>,
    headers: HeaderMap,
    Form(form): Form<ConnectForm>,
) -> Response {
    touch(&shared);
    let lang = lang(&headers);
    let networks = shared.view().networks.clone();
    let profile = match validate(&form, &networks) {
        Ok(profile) => profile,
        Err(error) => {
            let error = Some(lang.form_error(error));
            return page(&shared, lang, error, &form.network, &form.hidden);
        }
    };
    let ssid = profile.ssid.display();
    if let Err(error) = shared.request(Request::Join(profile)) {
        // Never lost in silence: the phone is told to try again.
        tracing::warn!(%error, "request of the portal refused");
        let busy = Some(lang.texts().busy);
        let mut response = page(&shared, lang, busy, &form.network, &form.hidden);
        *response.status_mut() = StatusCode::SERVICE_UNAVAILABLE;
        return response;
    }
    render(&TryingPage {
        lang: lang.code(),
        t: lang.texts(),
        ap_name: &shared.ap_name,
        ssid: &ssid,
        host: &crate::hostname(),
        short: crate::alias::NAME,
    })
}

async fn rescan(State(shared): State<Shared>) -> Response {
    touch(&shared);
    let (done, wait) = oneshot::channel();
    if shared.request(Request::Rescan(done)).is_ok()
        && tokio::time::timeout(RESCAN_WAIT, wait).await.is_err()
    {
        tracing::warn!("rescan not done in time");
    }
    (
        StatusCode::SEE_OTHER,
        [(header::LOCATION, "/".to_owned())],
        "",
    )
        .into_response()
}

/// One network of the list.
#[derive(Debug)]
pub struct Row {
    pub hex: String,
    pub name: String,
    pub bars: &'static str,
    pub secured: bool,
    pub checked: bool,
}

/// Signal strength, as bars.
pub fn bars(strength: u8) -> &'static str {
    match strength {
        75.. => "▂▄▆█",
        50..75 => "▂▄▆",
        25..50 => "▂▄",
        _ => "▂",
    }
}

#[derive(Template)]
#[template(path = "portal.html")]
struct PortalPage<'a> {
    lang: &'a str,
    t: &'a Texts,
    ap_name: &'a str,
    networks: Vec<Row>,
    failure: Option<String>,
    form_error: Option<&'a str>,
    scan_refused: bool,
    hidden: &'a str,
}

#[derive(Template)]
#[template(path = "trying.html")]
struct TryingPage<'a> {
    lang: &'a str,
    t: &'a Texts,
    ap_name: &'a str,
    ssid: &'a str,
    /// The name of the rabbit on the network (`nabaztag-664`: its
    /// interface at `http://nabaztag-664.local/`).
    host: &'a str,
    /// Its short name, `nabaztag.local` (alias.rs).
    short: &'a str,
}

/// The page of the portal; `selected` (hexadecimal) and `hidden` keep what
/// was typed when the form is shown again with an error.
fn page(
    shared: &Shared,
    lang: Lang,
    form_error: Option<&str>,
    selected: &str,
    hidden: &str,
) -> Response {
    let (networks, failure, scan_refused) = {
        let view = shared.view();
        let networks: Vec<Row> = view
            .networks
            .iter()
            .enumerate()
            .map(|(i, network)| {
                let hex = network.ssid.to_hex();
                Row {
                    checked: if selected.is_empty() {
                        i == 0
                    } else {
                        hex == selected
                    },
                    hex,
                    name: network.ssid.display(),
                    bars: bars(network.strength),
                    secured: network.secured,
                }
            })
            .collect();
        // The last attempt from the portal, else a network forgotten for
        // want of internet.
        let failure = view
            .failure
            .as_ref()
            .map(|(ssid, failure)| lang.last_attempt(&ssid.display(), *failure))
            .or_else(|| {
                no_internet_line(lang, std::fs::read_to_string(NO_INTERNET).ok().as_deref())
            });
        (networks, failure, view.scan_refused)
    };
    render(&PortalPage {
        lang: lang.code(),
        t: lang.texts(),
        ap_name: &shared.ap_name,
        networks,
        failure,
        form_error,
        scan_refused,
        hidden,
    })
}

fn render(template: &impl Template) -> Response {
    match template.render() {
        Ok(html) => ([(header::CACHE_CONTROL, "no-store")], Html(html)).into_response(),
        Err(error) => {
            tracing::error!(%error, "page not rendered");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::PskError;
    use crate::network::tests::{network, ssid};
    use axum::body::Body;
    use axum::http::Request as HttpRequest;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    type TestResult = anyhow::Result<()>;

    fn shared_with(networks: Vec<VisibleNetwork>) -> (Shared, mpsc::Receiver<Request>) {
        let (shared, receiver) = Shared::new("Nabaztag-664");
        shared.view().networks = networks;
        (shared, receiver)
    }

    async fn send(
        shared: &Shared,
        request: HttpRequest<Body>,
    ) -> anyhow::Result<(StatusCode, HeaderMap, String)> {
        let response = router(shared.clone()).oneshot(request).await?;
        let status = response.status();
        let headers = response.headers().clone();
        let body = response.into_body().collect().await?.to_bytes();
        Ok((status, headers, String::from_utf8(body.to_vec())?))
    }

    fn get_request(host: &str, path: &str, language: &str) -> anyhow::Result<HttpRequest<Body>> {
        Ok(HttpRequest::get(path)
            .header("host", host)
            .header("accept-language", language)
            .body(Body::empty())?)
    }

    /// A form posted by a French browser.
    fn post_form(path: &str, body: &str) -> anyhow::Result<HttpRequest<Body>> {
        Ok(HttpRequest::post(path)
            .header("host", "10.41.0.1")
            .header("accept-language", "fr-FR,fr;q=0.9")
            .header("content-type", "application/x-www-form-urlencoded")
            .body(Body::from(body.to_owned()))?)
    }

    #[tokio::test]
    async fn the_page_in_french_and_in_english() -> TestResult {
        let (shared, _requests) = shared_with(vec![
            network("Freebox", 80, true),
            network("Café", 30, false),
        ]);
        let (status, headers, body) =
            send(&shared, get_request("10.41.0.1", "/", "fr-FR,fr")?).await?;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers[header::CACHE_CONTROL], "no-store");
        assert!(body.contains("<html lang=\"fr\">"));
        assert!(body.contains("Connecter"));
        assert!(body.contains("Freebox"));
        assert!(body.contains(&ssid("Café").to_hex()));
        assert!(body.contains("▂▄▆█"));
        // No external resource, no JavaScript.
        assert!(!body.contains("src=") && !body.contains("<link") && !body.contains("<script"));
        let (_, _, body) = send(&shared, get_request("10.41.0.1:80", "/", "en-US")?).await?;
        assert!(body.contains("<html lang=\"en\">"));
        assert!(body.contains("Connect"));
        // Neither French nor English (a German phone, no header): English.
        for language in ["de-DE,de;q=0.9", ""] {
            let (_, _, body) = send(&shared, get_request("10.41.0.1", "/", language)?).await?;
            assert!(body.contains("<html lang=\"en\">"), "{language}");
            assert!(body.contains("Visible networks"), "{language}");
        }
        Ok(())
    }

    #[tokio::test]
    async fn the_detection_urls_of_phones_are_redirected() -> TestResult {
        let (shared, _requests) = shared_with(vec![]);
        for (host, path) in [
            ("connectivitycheck.gstatic.com", "/generate_204"),
            ("clients3.google.com", "/generate_204"),
            ("captive.apple.com", "/hotspot-detect.html"),
            ("www.msftconnecttest.com", "/connecttest.txt"),
            ("www.msftncsi.com", "/ncsi.txt"),
            ("detectportal.firefox.com", "/canonical.html"),
            ("example.com", "/"),
            ("10.41.0.1", "/anything"),
        ] {
            let (status, headers, _) = send(&shared, get_request(host, path, "")?).await?;
            assert_eq!(status, StatusCode::FOUND, "{host}{path}");
            assert_eq!(
                headers[header::LOCATION],
                "http://10.41.0.1/",
                "{host}{path}"
            );
        }
        // Without a Host header either.
        let request = HttpRequest::get("/").body(Body::empty())?;
        assert_eq!(send(&shared, request).await?.0, StatusCode::FOUND);
        Ok(())
    }

    #[tokio::test]
    async fn only_the_requests_of_the_portal_are_activity() -> TestResult {
        let (shared, _requests) = shared_with(vec![]);
        let before = shared.view().last_request;
        tokio::time::sleep(Duration::from_millis(5)).await;
        for (host, path) in [
            ("captive.apple.com", "/hotspot-detect.html"),
            ("198.51.100.20", "/"),
            ("10.41.0.1", "/generate_204"),
        ] {
            send(&shared, get_request(host, path, "")?).await?;
        }
        assert_eq!(shared.view().last_request, before);
        for host in ["10.41.0.1", "Nabaztag-664", "nabaztag-664.local:80"] {
            tokio::time::sleep(Duration::from_millis(5)).await;
            let last = shared.view().last_request;
            let (status, _, _) = send(&shared, get_request(host, "/", "")?).await?;
            assert_eq!(status, StatusCode::OK, "{host}");
            assert!(shared.view().last_request > last, "{host}");
        }
        Ok(())
    }

    #[tokio::test]
    async fn the_server_closes_its_connections_and_stops() -> TestResult {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let (shared, _requests) = shared_with(vec![]);
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?;
        let (stop, stopped) = oneshot::channel();
        let server = tokio::spawn(serve(listener, router(shared), stopped));
        let mut stream = TcpStream::connect(address).await?;
        stream
            .write_all(b"GET /generate_204 HTTP/1.1\r\nHost: example.com\r\n\r\n")
            .await?;
        // No keep-alive: the answer ends with the connection.
        let mut answer = String::new();
        tokio::time::timeout(Duration::from_secs(5), stream.read_to_string(&mut answer)).await??;
        assert!(answer.starts_with("HTTP/1.1 302"));
        assert!(answer.to_ascii_lowercase().contains("connection: close"));
        // An idle connection does not hold the server.
        let _idle = TcpStream::connect(address).await?;
        assert!(stop.send(()).is_ok());
        tokio::time::timeout(SHUTDOWN_WAIT + Duration::from_secs(1), server).await??;
        assert!(TcpStream::connect(address).await.is_err());
        Ok(())
    }

    #[tokio::test]
    async fn connections_beyond_the_limit_are_closed() -> TestResult {
        use tokio::io::AsyncReadExt;
        let (shared, _requests) = shared_with(vec![]);
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?;
        let (stop, stopped) = oneshot::channel();
        let server = tokio::spawn(serve(listener, router(shared), stopped));
        let mut idle = Vec::new();
        for _ in 0..MAX_CONNECTIONS {
            idle.push(TcpStream::connect(address).await?);
        }
        // Let the server accept them.
        tokio::time::sleep(Duration::from_millis(200)).await;
        let mut extra = TcpStream::connect(address).await?;
        let mut buffer = Vec::new();
        let read = tokio::time::timeout(Duration::from_secs(2), extra.read_to_end(&mut buffer));
        assert!(matches!(read.await, Ok(Ok(0))));
        assert!(stop.send(()).is_ok());
        tokio::time::timeout(SHUTDOWN_WAIT + Duration::from_secs(1), server).await??;
        Ok(())
    }

    #[tokio::test]
    async fn a_join_that_cannot_be_queued_says_so() -> TestResult {
        let (shared, mut requests) = shared_with(vec![network("Freebox", 80, true)]);
        // The queue is full (rescans nobody answers).
        while shared
            .request(Request::Rescan(oneshot::channel().0))
            .is_ok()
        {}
        let form = format!("network={}&password=motdepasse", ssid("Freebox").to_hex());
        let (status, _, body) = send(&shared, post_form("/connect", &form)?).await?;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert!(body.contains("occupé"));
        while let Ok(request) = requests.try_recv() {
            assert!(matches!(request, Request::Rescan(_)));
        }
        Ok(())
    }

    #[tokio::test]
    async fn untrusted_ssids_are_escaped() -> TestResult {
        let evil = "<script>x</script>\"'&";
        let (shared, _requests) = shared_with(vec![network(evil, 50, true)]);
        shared.view().failure = Some((ssid("<b>boom</b>"), Failure::WrongPassword));
        let (_, _, body) = send(&shared, get_request("10.41.0.1", "/", "fr")?).await?;
        assert!(!body.contains("<script>"));
        assert!(!body.contains("<b>boom"));
        // Askama escapes < as &lt; or &#60; depending on its version.
        assert!(body.contains("&lt;script&gt;x") || body.contains("&#60;script&#62;x"));
        assert!(!body.contains("\"'&"));
        assert!(body.contains("mot de passe refusé"));
        Ok(())
    }

    #[test]
    fn a_network_without_internet_is_said() {
        assert_eq!(no_internet_line(Lang::French, None), None);
        let line = no_internet_line(Lang::French, Some("Livebox-1234\nrest\n"));
        assert!(line.is_some_and(|line| line.contains("connecté à Livebox-1234, mais")));
        let long = "x".repeat(200);
        let line = no_internet_line(Lang::English, Some(&long)).unwrap_or_default();
        assert!(line.contains(&"x".repeat(NO_INTERNET_NAME_MAX)));
        assert!(!line.contains(&"x".repeat(NO_INTERNET_NAME_MAX + 1)));
        let line = no_internet_line(Lang::English, Some(""));
        assert!(line.is_some_and(|line| line.contains("the network chosen")));
    }

    #[tokio::test]
    async fn a_valid_form_goes_to_the_state_machine() -> TestResult {
        let (shared, mut requests) = shared_with(vec![network("Freebox", 80, true)]);
        let form = format!("network={}&password=motdepasse", ssid("Freebox").to_hex());
        let (status, _, body) = send(&shared, post_form("/connect", &form)?).await?;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("essaie de se connecter"));
        assert!(body.contains("Freebox"));
        assert!(body.contains(&format!("http://{}.local/", crate::hostname())));
        assert!(
            body.contains("<strong>http://nabaztag.local/</strong>"),
            "{body}"
        );
        match requests.try_recv()? {
            Request::Join(profile) => {
                assert_eq!(profile.ssid, ssid("Freebox"));
                assert_eq!(profile.psk.as_ref().map(Psk::as_str), Some("motdepasse"));
                assert!(!profile.hidden);
            }
            other => anyhow::bail!("unexpected {other:?}"),
        }
        Ok(())
    }

    #[tokio::test]
    async fn an_invalid_form_shows_the_error_and_keeps_the_choice() -> TestResult {
        let (shared, mut requests) = shared_with(vec![
            network("Freebox", 80, true),
            network("Voisin", 60, true),
        ]);
        let voisin = ssid("Voisin").to_hex();
        let form = format!("network={voisin}&password=court");
        let (status, _, body) = send(&shared, post_form("/connect", &form)?).await?;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("au moins 8 caractères"));
        assert!(body.contains(&format!("value=\"{voisin}\" checked")));
        assert!(requests.try_recv().is_err());
        Ok(())
    }

    #[tokio::test]
    async fn an_oversized_form_is_refused() -> TestResult {
        let (shared, mut requests) = shared_with(vec![]);
        let form = format!("hidden=x&password={}", "a".repeat(5000));
        let (status, _, _) = send(&shared, post_form("/connect", &form)?).await?;
        assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
        assert!(requests.try_recv().is_err());
        Ok(())
    }

    #[tokio::test]
    async fn a_rescan_is_asked_then_the_page_comes_back() -> TestResult {
        let (shared, mut requests) = shared_with(vec![]);
        let machine = tokio::spawn(async move {
            if let Some(Request::Rescan(done)) = requests.recv().await {
                let _ = done.send(());
            }
        });
        let (status, headers, _) = send(&shared, post_form("/rescan", "")?).await?;
        assert_eq!(status, StatusCode::SEE_OTHER);
        assert_eq!(headers[header::LOCATION], "/");
        machine.await?;
        Ok(())
    }

    fn form(network: &str, hidden: &str, password: &str) -> ConnectForm {
        ConnectForm {
            network: network.to_owned(),
            hidden: hidden.to_owned(),
            password: password.to_owned(),
        }
    }

    #[test]
    fn form_validation() {
        let networks = [network("Freebox", 80, true), network("Café", 30, false)];
        let freebox = ssid("Freebox").to_hex();
        let cafe = ssid("Café").to_hex();
        assert_eq!(
            validate(&form("", "", ""), &networks),
            Err(FormError::NoNetwork)
        );
        assert_eq!(
            validate(&form("", "   ", "x"), &networks),
            Err(FormError::NoNetwork)
        );
        assert_eq!(
            validate(&form("zz", "", ""), &networks),
            Err(FormError::InvalidSsid)
        );
        assert_eq!(
            validate(&form(&freebox, "", ""), &networks),
            Err(FormError::PasswordRequired)
        );
        assert_eq!(
            validate(&form(&freebox, "", "1234567"), &networks),
            Err(FormError::Password(PskError::TooShort))
        );
        assert_eq!(
            validate(&form(&freebox, "", &"g".repeat(64)), &networks),
            Err(FormError::Password(PskError::TooLong))
        );
        // 64 hexadecimal digits: a raw key.
        assert!(validate(&form(&freebox, "", &"a".repeat(64)), &networks).is_ok());
        // An open network: the password is not used.
        let open = validate(&form(&cafe, "", "whatever"), &networks);
        assert_eq!(open.map(|p| p.psk), Ok(None));
        // A hidden network, open or secured, wins over the checked one.
        let hidden = validate(&form(&freebox, " Caché ", ""), &networks);
        assert_eq!(
            hidden,
            Ok(ClientProfile {
                ssid: ssid("Caché"),
                psk: None,
                hidden: true
            })
        );
        let hidden = validate(&form("", "Caché", "motdepasse"), &networks);
        assert!(hidden.is_ok_and(|p| p.psk.is_some() && p.hidden));
        assert_eq!(
            validate(&form("", &"x".repeat(33), ""), &networks),
            Err(FormError::InvalidSsid)
        );
        assert_eq!(
            validate(&form("", "a\u{0}b", ""), &networks),
            Err(FormError::InvalidSsid)
        );
        // A network no longer in the list: secured if a password is given.
        let gone = ssid("Parti").to_hex();
        assert!(validate(&form(&gone, "", "motdepasse"), &networks).is_ok_and(|p| p.psk.is_some()));
    }

    #[test]
    fn signal_bars() {
        assert_eq!(bars(100), "▂▄▆█");
        assert_eq!(bars(75), "▂▄▆█");
        assert_eq!(bars(74), "▂▄▆");
        assert_eq!(bars(25), "▂▄");
        assert_eq!(bars(0), "▂");
    }
}
