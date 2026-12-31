//! Downloading a publication of a third-party application
//! (`crate::externes`) from the address given in the interface, and
//! checking the address of a radio ([`Fetcher::radio`], which takes
//! `http://`, and the local network for a radio typed by the owner whose
//! address says the house: `nabweb_settings::address::is_house_host`, the
//! rule nabd-rs applies again when it plays it).
//! HTTPS only, redirections included (five at most); never an address of
//! the rabbit itself (loopback, link-local, or one of its interfaces:
//! `nabweb_settings::address::is_the_rabbit`), and none of the local
//! network unless the setting allows it (checked on every name resolved and
//! every address written as such, so that a name resolved again, or a
//! redirection, cannot lead there: no request forgery towards the local
//! network); sizes and durations bounded; no proxy. A failure to connect
//! says nothing of why (refused, timed out…): the page cannot be used to
//! probe the ports of the local network. The radio alone tells an address
//! that answers (but not with a sound) from one that does not, for the
//! owner signed in only (the card of the radios).

use std::net::IpAddr;

use nabhttp::{GuardedResolver, MAX_REDIRECTIONS};
use nabweb_settings::address::allowed;
use std::sync::Arc;
use std::time::Duration;

use reqwest::Url;

use crate::externes::{
    AUTHOR_KEY, MAX_ARCHIVE, MAX_SMALL, MAX_SOURCE, Publication, Refusal, SUMS, SUMS_SIGNATURE,
};

/// Longest wait for a connection, and for each file.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Longest wait for the headers of a radio (the form waits for them).
const RADIO_TIMEOUT: Duration = Duration::from_secs(10);
const FILE_TIMEOUT: Duration = Duration::from_secs(120);

/// Why a publication could not be downloaded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchError {
    /// Not an address, a too long one, or one with a user, a query or a
    /// fragment.
    Address,
    /// Not `https://` (the address or a redirection).
    NotHttps,
    /// An address the setting does not allow (the host).
    Private(String),
    /// More than MAX_REDIRECTIONS redirections.
    Redirections,
    /// A file answered with this HTTP status.
    Status(String, u16),
    /// A file larger than allowed.
    TooLarge(String),
    /// The server could not be reached, or the download failed: the
    /// reason, for the log only.
    Unreachable(String),
    /// The files do not make a valid publication.
    Refused(Refusal),
}

impl std::fmt::Display for FetchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FetchError::Address => write!(f, "not a valid address"),
            FetchError::NotHttps => write!(f, "HTTPS only"),
            FetchError::Private(host) => write!(f, "{host}: an address of the local network"),
            FetchError::Redirections => write!(f, "too many redirections"),
            FetchError::Status(file, status) => write!(f, "{file}: HTTP status {status}"),
            FetchError::TooLarge(file) => write!(f, "{file}: too large"),
            FetchError::Unreachable(reason) => write!(f, "download failed: {reason}"),
            FetchError::Refused(refusal) => write!(f, "{refusal}"),
        }
    }
}

impl std::error::Error for FetchError {}

/// The folder of a publication, from the address given: the folder
/// itself (with or without its final `/`), or its `SHA256SUMS`. Its text
/// (normalised) is what the tool logs as the source.
pub fn publication_folder(address: &str) -> Result<Url, FetchError> {
    let address = address.trim();
    if address.len() > MAX_SOURCE {
        return Err(FetchError::Address);
    }
    let mut url = Url::parse(address).map_err(|_| FetchError::Address)?;
    if url.scheme() != "https" {
        return Err(FetchError::NotHttps);
    }
    if !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || url.host().is_none()
    {
        return Err(FetchError::Address);
    }
    let path = url.path().to_owned();
    let folder = match path.strip_suffix(SUMS) {
        Some(folder) if folder.ends_with('/') => folder.to_owned(),
        _ if path.ends_with('/') => path,
        _ => format!("{path}/"),
    };
    url.set_path(&folder);
    // Normalised (encoded, a final `/`): still within the limit of the tool.
    if url.as_str().len() > MAX_SOURCE {
        return Err(FetchError::Address);
    }
    Ok(url)
}

/// Which addresses a download may reach.
#[derive(Debug, Clone, Copy)]
struct Policy {
    /// Those of the local network (setting `private_addresses`).
    allow_private: bool,
    /// The loopback: never on the rabbit; the tests serve on 127.0.0.1.
    loopback: bool,
}

impl Policy {
    fn allows(self, address: IpAddr) -> bool {
        // The tests: TEST_HOME plays the network of the house.
        #[cfg(test)]
        if self.loopback && address == IpAddr::V4(TEST_HOME) {
            return self.allow_private;
        }
        allowed(address, self.allow_private) || (self.loopback && address.is_loopback())
    }
}

/// The tests: 127.0.0.2 plays the network of the house (Linux answers on
/// the whole of 127/8), the names `*.maison.test` (names of the Internet)
/// and `radio.lan` (a name of the house) lead there, `*.internet.test` to
/// 127.0.0.1 (the Internet); there is no DNS in the tests.
#[cfg(test)]
pub(crate) const TEST_HOME: std::net::Ipv4Addr = std::net::Ipv4Addr::new(127, 0, 0, 2);

#[cfg(test)]
fn test_names(name: &str) -> Option<IpAddr> {
    if name.ends_with(".maison.test") || name == "radio.lan" {
        Some(IpAddr::V4(TEST_HOME))
    } else if name.ends_with(".internet.test") {
        Some(IpAddr::V4(std::net::Ipv4Addr::LOCALHOST))
    } else {
        None
    }
}

/// Refuses an address written as such (not a name) if the policy does not
/// allow it.
fn check_literal(url: &Url, policy: Policy) -> Result<(), FetchError> {
    let host = url.host_str().ok_or(FetchError::Address)?;
    let unbracketed = host.trim_start_matches('[').trim_end_matches(']');
    let Ok(address) = unbracketed.parse::<IpAddr>() else {
        // A name: checked when resolved (GuardedResolver).
        return Ok(());
    };
    if policy.allows(address) {
        Ok(())
    } else {
        Err(FetchError::Private(address.to_string()))
    }
}

/// Whether a redirection may be followed: `https://` (unless `https` is
/// off: tests), its address allowed, at most MAX_REDIRECTIONS.
fn redirection_allowed(
    url: &Url,
    previous: usize,
    https: bool,
    policy: Policy,
) -> Result<(), FetchError> {
    if previous >= MAX_REDIRECTIONS {
        return Err(FetchError::Redirections);
    }
    if https && url.scheme() != "https" {
        return Err(FetchError::NotHttps);
    }
    if !https && !matches!(url.scheme(), "https" | "http") {
        return Err(FetchError::NotHttps);
    }
    check_literal(url, policy)
}

/// Downloads publications.
#[derive(Debug, Clone, Copy)]
pub struct Fetcher {
    policy: Policy,
    /// HTTPS only: always, but for the tests (no certificate there).
    https: bool,
}

impl Fetcher {
    /// `allow_private`: the setting `private_addresses`.
    pub fn new(allow_private: bool) -> Fetcher {
        Fetcher {
            policy: Policy {
                allow_private,
                loopback: false,
            },
            https: true,
        }
    }

    /// For the address of a radio, which the rabbit will play: `http://`
    /// too, never the rabbit itself nor a link-local address; the local
    /// network only if `allow_private` (a radio of the house, typed by its
    /// owner, its address saying the house: `is_house_host`; not one from
    /// elsewhere: the directory, the family).
    pub fn radio(allow_private: bool) -> Fetcher {
        Fetcher {
            policy: Policy {
                allow_private,
                loopback: false,
            },
            https: false,
        }
    }

    /// The same, the loopback allowed: the servers of the tests listen on
    /// 127.0.0.1.
    #[cfg(test)]
    pub fn with_loopback(mut self) -> Fetcher {
        self.policy.loopback = true;
        self
    }

    /// The type of content (`Content-Type`, None if not said) that `url`
    /// answers, a success, within RADIO_TIMEOUT. Only the headers are
    /// read: a radio never ends. An answer that is not HTTP/1.x (a
    /// SHOUTcast server: `ICY 200 OK`, which the rabbit plays) says no type.
    pub async fn content_type(self, url: &Url) -> Result<Option<String>, FetchError> {
        check_literal(url, self.policy)?;
        let client = self.client()?;
        let response = match tokio::time::timeout(RADIO_TIMEOUT, client.get(url.clone()).send())
            .await
            .map_err(|_| FetchError::Unreachable("no answer".to_owned()))?
        {
            Ok(response) => response,
            Err(error) if not_http(&error) => {
                tracing::info!("radio: an answer that is not HTTP (SHOUTcast?), type unknown");
                return Ok(None);
            }
            Err(error) => return Err(reason(error)),
        };
        if !response.status().is_success() {
            return Err(FetchError::Status(
                "radio".to_owned(),
                response.status().as_u16(),
            ));
        }
        Ok(response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned))
    }

    fn client(self) -> Result<reqwest::Client, FetchError> {
        let (https, policy) = (self.https, self.policy);
        let redirections = reqwest::redirect::Policy::custom(move |attempt| {
            match redirection_allowed(attempt.url(), attempt.previous().len(), https, policy) {
                Ok(()) => attempt.follow(),
                Err(error) => attempt.error(error),
            }
        });
        let resolver = GuardedResolver::new(move |address| policy.allows(address));
        #[cfg(test)]
        let resolver = resolver.with_names(test_names);
        reqwest::Client::builder()
            .https_only(https)
            .no_proxy()
            .redirect(redirections)
            .dns_resolver(Arc::new(resolver))
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(FILE_TIMEOUT)
            .user_agent(concat!("nabweb-rs/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|error| FetchError::Unreachable(error.to_string()))
    }

    /// The four files of the publication in `folder` (see
    /// [`publication_folder`]: `SHA256SUMS` first, then the archive it
    /// names), its signature checked before the archive is downloaded.
    pub async fn fetch(self, folder: &Url) -> Result<Publication, FetchError> {
        check_literal(folder, self.policy)?;
        let client = self.client()?;
        let file = |name: &str| folder.join(name).map_err(|_| FetchError::Address);
        let sums = get(&client, file(SUMS)?, SUMS, MAX_SMALL).await?;
        let signature = get(&client, file(SUMS_SIGNATURE)?, SUMS_SIGNATURE, MAX_SMALL).await?;
        let key = get(&client, file(AUTHOR_KEY)?, AUTHOR_KEY, MAX_SMALL).await?;
        let mut publication = Publication {
            sums,
            signature,
            key,
            archive: Vec::new(),
        };
        // Signed by its key, before the archive is downloaded; the known
        // key is checked with the rest (`externes::admit`).
        let (_, _, archive) =
            crate::externes::verify_signature(&publication).map_err(FetchError::Refused)?;
        let archive = archive.as_str();
        publication.archive = get(&client, file(archive)?, archive, MAX_ARCHIVE).await?;
        Ok(publication)
    }
}

/// A file of at most `max` bytes, answered 200.
async fn get(
    client: &reqwest::Client,
    url: Url,
    name: &str,
    max: usize,
) -> Result<Vec<u8>, FetchError> {
    let mut response = client.get(url).send().await.map_err(reason)?;
    if response.status() != reqwest::StatusCode::OK {
        return Err(FetchError::Status(
            name.to_owned(),
            response.status().as_u16(),
        ));
    }
    crate::http::read_limited(&mut response, max)
        .await
        .map_err(|error| match error {
            crate::http::BodyError::TooLarge => FetchError::TooLarge(name.to_owned()),
            other => FetchError::Unreachable(other.to_string()),
        })
}

/// Whether the server answered, but not in HTTP/1.x (hyper could not read
/// its status line, as `ICY 200 OK`): a connection refused, timed out or
/// closed without a word is not one.
fn not_http(error: &reqwest::Error) -> bool {
    let mut source = std::error::Error::source(error);
    while let Some(cause) = source {
        if cause
            .downcast_ref::<hyper::Error>()
            .is_some_and(hyper::Error::is_parse)
        {
            return true;
        }
        source = cause.source();
    }
    false
}

/// Our refusal, if the error of reqwest carries one (redirection, or the
/// resolver: `nabhttp::Refused`), else the error and its causes, without
/// the address.
fn reason(error: reqwest::Error) -> FetchError {
    let mut causes = Vec::new();
    let error = error.without_url();
    let mut source: Option<&(dyn std::error::Error + 'static)> = Some(&error);
    while let Some(cause) = source {
        if let Some(refusal) = cause.downcast_ref::<FetchError>() {
            return refusal.clone();
        }
        if let Some(nabhttp::Refused(host)) = cause.downcast_ref::<nabhttp::Refused>() {
            return FetchError::Private(host.clone());
        }
        causes.push(cause.to_string());
        source = cause.source();
    }
    if error.is_builder() && causes.iter().any(|cause| cause.contains("scheme")) {
        return FetchError::NotHttps;
    }
    FetchError::Unreachable(causes.join(": "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::externes::tests::{Author, example};
    use axum::Router;
    use axum::extract::Path;
    use axum::http::StatusCode;
    use axum::response::IntoResponse;
    use axum::routing::get;
    use nabweb_settings::address::is_the_rabbit;
    use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};

    /// The addresses of the rabbit's own interfaces: refused, the local
    /// network allowed or not; those of other machines are not its own.
    #[test]
    fn adresses_du_lapin() {
        let v4 = |a, b, c, d| IpAddr::V4(Ipv4Addr::new(a, b, c, d));
        assert!(is_the_rabbit(v4(127, 0, 0, 1)));
        assert!(is_the_rabbit(IpAddr::V6(Ipv6Addr::from([
            0, 0, 0, 0, 0, 0xffff, 0x7f00, 1
        ]))));
        for other in [v4(192, 0, 2, 1), v4(198, 51, 100, 7), v4(1, 1, 1, 1)] {
            assert!(!is_the_rabbit(other), "{other}");
        }
        // The address of this machine on its network, if it has one (the
        // system chooses it for a route; nothing is sent).
        let local = std::net::UdpSocket::bind("0.0.0.0:0")
            .and_then(|socket| {
                socket.connect(SocketAddr::new(v4(192, 0, 2, 1), 9))?;
                socket.local_addr()
            })
            .map(|address| address.ip());
        if let Ok(local) = local
            && !local.is_unspecified()
        {
            assert!(is_the_rabbit(local), "{local}");
            assert!(!allowed(local, true), "{local}");
            assert!(!allowed(local, false), "{local}");
        }
    }

    /// With the local network allowed, the rabbit itself and the link-local
    /// addresses stay refused, in every form.
    #[test]
    fn adresses_privees_permises() {
        let v4 = |a, b, c, d| IpAddr::V4(Ipv4Addr::new(a, b, c, d));
        let v6 = |segments: [u16; 8]| IpAddr::V6(Ipv6Addr::from(segments));
        for local in [
            v4(192, 168, 1, 20),
            v4(10, 0, 0, 2),
            v6([0xfd00, 0, 0, 0, 0, 0, 0, 1]),
        ] {
            assert!(!allowed(local, false), "{local}");
            assert!(allowed(local, true), "{local}");
        }
        for rabbit in [
            v4(127, 0, 0, 1),
            v4(0, 0, 0, 0),
            v4(169, 254, 169, 254),
            v6([0, 0, 0, 0, 0, 0, 0, 1]),
            v6([0; 8]),
            v6([0xfe80, 0, 0, 0, 0, 0, 0, 1]),
            v6([0, 0, 0, 0, 0, 0xffff, 0x7f00, 1]),
            v6([0, 0, 0, 0, 0, 0xffff, 0xa9fe, 0xa9fe]),
            v6([0x64, 0xff9b, 0, 0, 0, 0, 0x7f00, 1]),
            v6([0x2002, 0x7f00, 1, 0, 0, 0, 0, 1]),
            v6([0, 0, 0, 0, 0, 0, 0x7f00, 1]),
        ] {
            assert!(!allowed(rabbit, true), "{rabbit}");
        }
    }

    #[test]
    fn dossier_de_la_publication() {
        let folder = |address: &str| publication_folder(address).map(|url| url.to_string());
        let expected = Ok("https://potager.example/v1/".to_owned());
        assert_eq!(folder("https://potager.example/v1/"), expected);
        assert_eq!(folder("https://potager.example/v1"), expected);
        assert_eq!(folder(" https://potager.example/v1/SHA256SUMS "), expected);
        assert_eq!(
            folder("https://potager.example/"),
            Ok("https://potager.example/".to_owned())
        );
        assert_eq!(
            folder("http://potager.example/v1/"),
            Err(FetchError::NotHttps)
        );
        assert_eq!(
            folder("ftp://potager.example/v1/"),
            Err(FetchError::NotHttps)
        );
        assert_eq!(folder("file:///etc/"), Err(FetchError::NotHttps));
        for address in [
            "",
            "potager.example/v1",
            "https://mireille:secret@potager.example/v1/",
            "https://potager.example/v1/?x=1",
            "https://potager.example/v1/#x",
        ] {
            assert_eq!(folder(address), Err(FetchError::Address), "{address}");
        }
        let long = format!("https://potager.example/{}", "a".repeat(MAX_SOURCE));
        assert_eq!(folder(&long), Err(FetchError::Address));
        // Within the limit as written, beyond it once encoded.
        let encoded = format!("https://potager.example/{}", "é".repeat(200));
        assert!(encoded.len() <= MAX_SOURCE);
        assert_eq!(folder(&encoded), Err(FetchError::Address));
    }

    #[test]
    fn redirections() -> anyhow::Result<()> {
        let url = |text: &str| Url::parse(text);
        let public_only = Policy {
            allow_private: false,
            loopback: false,
        };
        let allowed = |text: &str, previous| -> anyhow::Result<Result<(), FetchError>> {
            Ok(redirection_allowed(
                &url(text)?,
                previous,
                true,
                public_only,
            ))
        };
        assert_eq!(allowed("https://objects.example/a?sig=1", 0)?, Ok(()));
        assert_eq!(
            allowed("http://objects.example/a", 0)?,
            Err(FetchError::NotHttps)
        );
        assert_eq!(
            allowed("https://objects.example/a", 5)?,
            Err(FetchError::Redirections)
        );
        let private = format!("https://{}/a", Ipv4Addr::new(192, 168, 1, 20));
        assert!(matches!(allowed(&private, 0)?, Err(FetchError::Private(_))));
        let loopback = format!("https://[{}]/a", Ipv6Addr::LOCALHOST);
        assert!(matches!(
            allowed(&loopback, 0)?,
            Err(FetchError::Private(_))
        ));
        let with_private = Policy {
            allow_private: true,
            loopback: false,
        };
        assert_eq!(
            redirection_allowed(&url(&private)?, 0, true, with_private),
            Ok(())
        );
        assert!(matches!(
            redirection_allowed(&url(&loopback)?, 0, true, with_private),
            Err(FetchError::Private(_))
        ));
        Ok(())
    }

    /// Serves the files of a publication over HTTP on 127.0.0.1 (HTTPS
    /// is off for these tests: no certificate), with a few more routes.
    async fn server(publication: crate::externes::Publication) -> anyhow::Result<String> {
        let archive = publication.archive.clone();
        let routes = Router::new()
            .route(
                "/v1/SHA256SUMS",
                get({
                    let sums = publication.sums.clone();
                    move || async move { sums }
                }),
            )
            .route(
                "/v1/SHA256SUMS.sig",
                get({
                    let signature = publication.signature.clone();
                    move || async move { signature }
                }),
            )
            .route(
                "/v1/auteur.pub",
                get({
                    let key = publication.key.clone();
                    move || async move { key }
                }),
            )
            .route(
                "/v1/clignote-1.0.0.tar.gz",
                get(move || async move { archive }),
            )
            .route(
                "/redirige/{file}",
                get(|Path(file): Path<String>| async move {
                    (StatusCode::FOUND, [("location", format!("/v1/{file}"))]).into_response()
                }),
            )
            .route(
                "/boucle/SHA256SUMS",
                get(|| async {
                    (StatusCode::FOUND, [("location", "/boucle/SHA256SUMS")]).into_response()
                }),
            )
            .route(
                "/grand/SHA256SUMS",
                get(|| async { vec![b'a'; MAX_SMALL + 1] }),
            );
        crate::http::tests::serve(routes).await
    }

    /// HTTP (no certificate in the tests); `loopback`: the server of the
    /// tests, on 127.0.0.1.
    fn for_tests(allow_private: bool, loopback: bool) -> Fetcher {
        Fetcher {
            policy: Policy {
                allow_private,
                loopback,
            },
            https: false,
        }
    }

    /// `publication_folder` asks for https; the tests serve http.
    async fn fetch_http(fetcher: Fetcher, address: &str) -> Result<Publication, FetchError> {
        fetcher
            .fetch(&Url::parse(address).map_err(|_| FetchError::Address)?)
            .await
    }

    /// A server that answers `answer` to the first connection, then
    /// closes it: its address.
    async fn raw_server(answer: &'static [u8]) -> anyhow::Result<std::net::SocketAddr> {
        raw_server_at(Ipv4Addr::LOCALHOST, answer).await
    }

    /// The same on `address` (TEST_HOME: the house).
    async fn raw_server_at(
        address: Ipv4Addr,
        answer: &'static [u8],
    ) -> anyhow::Result<std::net::SocketAddr> {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind((address, 0)).await?;
        let address = listener.local_addr()?;
        tokio::spawn(async move {
            if let Ok((mut socket, _)) = listener.accept().await {
                let mut request = [0; 1024];
                let _ = socket.read(&mut request).await;
                let _ = socket.write_all(answer).await;
            }
        });
        Ok(address)
    }

    /// A SHOUTcast radio (`ICY 200 OK`) answers without a type; a server
    /// that closes without a word, or nothing listening, is unreachable.
    #[tokio::test]
    async fn icy_radio_says_no_type() -> anyhow::Result<()> {
        let radio = Fetcher::radio(true).with_loopback();
        let icy = raw_server(b"ICY 200 OK\r\ncontent-type: audio/mpeg\r\n\r\n").await?;
        let answered = radio
            .content_type(&Url::parse(&format!("http://{icy}/"))?)
            .await;
        assert_eq!(answered, Ok(None));
        let silent = raw_server(b"").await?;
        let closed = radio
            .content_type(&Url::parse(&format!("http://{silent}/"))?)
            .await;
        assert!(
            matches!(closed, Err(FetchError::Unreachable(_))),
            "{closed:?}"
        );
        let nobody = std::net::TcpListener::bind("127.0.0.1:0")?.local_addr()?;
        let refused = radio
            .content_type(&Url::parse(&format!("http://{nobody}/"))?)
            .await;
        assert!(
            matches!(refused, Err(FetchError::Unreachable(_))),
            "{refused:?}"
        );
        Ok(())
    }

    /// The house (`TEST_HOME`), by its address or by a name: allowed for a
    /// radio typed by the owner, refused for one from elsewhere; the
    /// Internet of the tests allowed for both.
    #[tokio::test]
    async fn radio_of_the_house_by_name() -> anyhow::Result<()> {
        let answer = b"HTTP/1.1 200 OK\r\ncontent-type: audio/mpeg\r\n\r\n";
        for (allow_private, expected) in [
            (true, Ok(Some("audio/mpeg".to_owned()))),
            (
                false,
                Err(FetchError::Private("radio.maison.test".to_owned())),
            ),
        ] {
            let house = raw_server_at(TEST_HOME, answer).await?;
            let radio = Fetcher::radio(allow_private).with_loopback();
            let url = Url::parse(&format!("http://radio.maison.test:{}/", house.port()))?;
            assert_eq!(radio.content_type(&url).await, expected, "{allow_private}");
            let internet = raw_server(answer).await?;
            let url = Url::parse(&format!("http://radio.internet.test:{}/", internet.port()))?;
            assert_eq!(
                radio.content_type(&url).await,
                Ok(Some("audio/mpeg".to_owned()))
            );
        }
        Ok(())
    }

    /// The radio is never the rabbit itself: the loopback (written or by
    /// name) and the link-local addresses are refused before any request.
    #[tokio::test]
    async fn radio_never_the_rabbit() -> anyhow::Result<()> {
        let served = raw_server(b"HTTP/1.1 200 OK\r\ncontent-type: audio/mpeg\r\n\r\n").await?;
        let port = served.port();
        for address in [
            format!("http://127.0.0.1:{port}/"),
            format!("http://[::1]:{port}/"),
            "http://169.254.0.1/".to_owned(),
            "http://[fe80::1]/".to_owned(),
        ] {
            let refused = Fetcher::radio(true)
                .content_type(&Url::parse(&address)?)
                .await;
            assert!(
                matches!(refused, Err(FetchError::Private(_))),
                "{address}: {refused:?}"
            );
        }
        let by_name = Fetcher::radio(true)
            .content_type(&Url::parse(&format!("http://localhost:{port}/"))?)
            .await;
        assert_eq!(by_name, Err(FetchError::Private("localhost".to_owned())));
        // A radio from elsewhere (the directory, the family): the local
        // network refused too, written as such or by a redirection.
        for address in [
            "http://192.0.2.2/",
            "http://192.0.2.1:8000/",
            "http://[fd00::1]/",
        ] {
            let refused = Fetcher::radio(false)
                .content_type(&Url::parse(address)?)
                .await;
            assert!(
                matches!(refused, Err(FetchError::Private(_))),
                "{address}: {refused:?}"
            );
        }
        assert!(
            redirection_allowed(
                &Url::parse("http://192.0.2.2/")?,
                0,
                false,
                Fetcher::radio(false).policy
            )
            .is_err()
        );
        assert!(
            redirection_allowed(
                &Url::parse("http://192.0.2.2/")?,
                0,
                false,
                Fetcher::radio(true).policy
            )
            .is_ok()
        );
        let allowed = Fetcher::radio(true)
            .with_loopback()
            .content_type(&Url::parse(&format!("http://127.0.0.1:{port}/"))?)
            .await;
        assert_eq!(allowed, Ok(Some("audio/mpeg".to_owned())));
        Ok(())
    }

    #[tokio::test]
    async fn telechargements() -> anyhow::Result<()> {
        let publication = example(&Author::new(7)?, &[])?;
        let address = server(publication.clone()).await?;
        let port = address.rsplit(':').next().unwrap_or_default().to_owned();
        let served = for_tests(true, true);
        // Downloaded, redirection followed.
        let fetched = fetch_http(served, &format!("http://{address}/v1/")).await;
        assert_eq!(fetched.as_ref(), Ok(&publication));
        let redirected = fetch_http(served, &format!("http://{address}/redirige/")).await;
        assert_eq!(redirected.as_ref(), Ok(&publication));
        // The rabbit itself: refused, the local network allowed or not,
        // written as such or as a name resolved to it.
        for allow_private in [false, true] {
            let refused = for_tests(allow_private, false);
            let literal = fetch_http(refused, &format!("http://{address}/v1/")).await;
            assert!(
                matches!(literal, Err(FetchError::Private(_))),
                "{literal:?}"
            );
            let by_name = fetch_http(refused, &format!("http://localhost:{port}/v1/")).await;
            assert_eq!(by_name, Err(FetchError::Private("localhost".to_owned())));
        }
        // Redirections without end, a file too large, a missing one.
        let looping = fetch_http(served, &format!("http://{address}/boucle/")).await;
        assert_eq!(looping, Err(FetchError::Redirections));
        let large = fetch_http(served, &format!("http://{address}/grand/")).await;
        assert_eq!(large, Err(FetchError::TooLarge(SUMS.to_owned())));
        let missing = fetch_http(served, &format!("http://{address}/absent/")).await;
        assert_eq!(missing, Err(FetchError::Status(SUMS.to_owned(), 404)));
        // Nothing listens: the same failure whatever the reason.
        let closed = std::net::TcpListener::bind("127.0.0.1:0")?.local_addr()?;
        let nobody = fetch_http(served, &format!("http://{closed}/v1/")).await;
        assert!(
            matches!(nobody, Err(FetchError::Unreachable(_))),
            "{nobody:?}"
        );
        // HTTPS asked: the http server is refused (here, by reqwest).
        let https = Fetcher {
            https: true,
            ..served
        }
        .fetch(&Url::parse(&format!("http://{address}/v1/"))?)
        .await;
        assert_eq!(https, Err(FetchError::NotHttps));
        Ok(())
    }
}
