//! Downloading a publication of a third-party application
//! (`crate::externes`) from the address given in the interface: HTTPS
//! only, redirections included (five at most); never an address of the
//! rabbit itself (loopback, or one of its interfaces: [`is_own`]) nor a
//! link-local one, and none of the local
//! network unless the setting allows it (checked on every name resolved and
//! every address written as such, so that a name resolved again, or a
//! redirection, cannot lead there: no request forgery towards the local
//! network); sizes and durations bounded; no proxy. A failure to connect
//! says nothing of why (refused, timed out…): the page cannot be used to
//! probe the ports of the local network.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use reqwest::Url;

use crate::externes::{
    AUTHOR_KEY, MAX_ARCHIVE, MAX_SMALL, MAX_SOURCE, Publication, Refusal, SUMS, SUMS_SIGNATURE,
};

/// Longest wait for a connection, and for each file.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const FILE_TIMEOUT: Duration = Duration::from_secs(120);
const MAX_REDIRECTIONS: usize = 5;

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

/// The IPv4 address an IPv6 one carries, as the network delivers it:
/// mapped (`::ffff:a.b.c.d`), translated (`::ffff:0:a.b.c.d`), NAT64
/// (`64:ff9b::/96`), 6to4 (`2002::/16`).
fn embedded_ipv4(v6: Ipv6Addr) -> Option<Ipv4Addr> {
    if let Some(v4) = v6.to_ipv4_mapped() {
        return Some(v4);
    }
    let segments = v6.segments();
    let octets = v6.octets();
    let [.., a, b, c, d] = octets;
    if segments[..6] == [0, 0, 0, 0, 0xffff, 0] || segments[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
        return Some(Ipv4Addr::new(a, b, c, d));
    }
    if segments[0] == 0x2002 {
        let [_, _, a, b, c, d, ..] = octets;
        return Some(Ipv4Addr::new(a, b, c, d));
    }
    None
}

/// Whether an address can be reached on the Internet: not the rabbit, not
/// the local network, not a reserved, documentation or tunnel range.
/// Mapped and translated IPv4 addresses are judged as IPv4.
pub fn is_public(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(v4) => is_public_v4(v4),
        IpAddr::V6(v6) => {
            if let Some(v4) = embedded_ipv4(v6) {
                return is_public_v4(v4);
            }
            let segments = v6.segments();
            !(v6.is_unspecified()
                || v6.is_loopback()
                || v6.is_multicast()
                // ::/96 (IPv4-compatible, deprecated), unique local
                // fc00::/7, link-local fe80::/10, site-local fec0::/10,
                // documentation 2001:db8::/32, discard 100::/64, Teredo
                // 2001::/32 (an IPv4 address behind it), ORCHID
                // 2001:10::/28, local-use NAT64 64:ff9b:1::/48.
                || segments[..6] == [0; 6]
                || segments[0] & 0xfe00 == 0xfc00
                || segments[0] & 0xffc0 == 0xfe80
                || segments[0] & 0xffc0 == 0xfec0
                || segments[..2] == [0x2001, 0xdb8]
                || segments[..4] == [0x100, 0, 0, 0]
                || segments[..2] == [0x2001, 0]
                || (segments[0] == 0x2001 && segments[1] & 0xfff0 == 0x10)
                || segments[..3] == [0x64, 0xff9b, 1])
        }
    }
}

fn is_public_v4(v4: Ipv4Addr) -> bool {
    let [a, b, c, _] = v4.octets();
    !(v4.is_unspecified()
        || v4.is_loopback()
        || v4.is_private()
        || v4.is_link_local()
        || v4.is_broadcast()
        || v4.is_multicast()
        || v4.is_documentation()
        || a == 0
        // Shared address space (carrier-grade NAT) 100.64.0.0/10,
        // IETF protocol assignments 192.0.0.0/24, benchmarking
        // 198.18.0.0/15, reserved 240.0.0.0/4.
        || (a == 100 && b & 0xc0 == 64)
        || (a == 192 && b == 0 && c == 0)
        || (a == 198 && b & 0xfe == 18)
        || a >= 240)
}

/// The rabbit itself, or its link only: the loopback, the unspecified
/// address, the link-local ranges (IPv4, IPv6, and IPv4 within IPv6).
fn is_rabbit_or_link(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_unspecified() || v4.is_link_local(),
        IpAddr::V6(v6) => match embedded_ipv4(v6) {
            Some(v4) => is_rabbit_or_link(IpAddr::V4(v4)),
            None => {
                v6.is_loopback()
                    || v6.is_unspecified()
                    || v6.segments()[0] & 0xffc0 == 0xfe80
                    || v6.segments()[..6] == [0; 6]
            }
        },
    }
}

/// Whether a download may go to `address`: a public one, or, if the
/// setting allows the local network, any but the rabbit and the link-local
/// ones. Never an address of the rabbit's interfaces ([`is_own`]): its
/// address on the local network, or a public one (IPv6).
pub fn allowed(address: IpAddr, allow_private: bool) -> bool {
    (is_public(address) || (allow_private && !is_rabbit_or_link(address))) && !is_own(address)
}

/// Whether `address` (or the IPv4 address it carries) is one of the
/// rabbit's own: the system lets a socket be bound to it (an address of
/// another machine cannot be: `EADDRNOTAVAIL`). Asked of the system at each
/// check, without reading its interfaces: they change (DHCP, Wi-Fi).
fn is_own(address: IpAddr) -> bool {
    let bindable = |address: IpAddr| std::net::UdpSocket::bind(SocketAddr::new(address, 0)).is_ok();
    let carried = match address {
        IpAddr::V6(v6) => embedded_ipv4(v6).map(IpAddr::V4),
        IpAddr::V4(_) => None,
    };
    bindable(address) || carried.is_some_and(bindable)
}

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
        allowed(address, self.allow_private) || (self.loopback && address.is_loopback())
    }
}

/// Refuses an address written as such (not a name) if the policy does not
/// allow it.
fn check_literal(url: &Url, policy: Policy) -> Result<(), FetchError> {
    let host = url.host_str().ok_or(FetchError::Address)?;
    let unbracketed = host.trim_start_matches('[').trim_end_matches(']');
    let Ok(address) = unbracketed.parse::<IpAddr>() else {
        // A name: checked when resolved (PublicResolver).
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

/// Resolves names as the system does, then refuses the name if one of its
/// addresses is not allowed: every connection goes to an address checked
/// here.
struct PublicResolver {
    policy: Policy,
}

impl reqwest::dns::Resolve for PublicResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let policy = self.policy;
        let host = name.as_str().to_owned();
        Box::pin(async move {
            let addresses: Vec<SocketAddr> =
                tokio::net::lookup_host((host.as_str(), 0)).await?.collect();
            if addresses.iter().any(|address| !policy.allows(address.ip())) {
                return Err(
                    Box::new(FetchError::Private(host)) as Box<dyn std::error::Error + Send + Sync>
                );
            }
            Ok(Box::new(addresses.into_iter()) as reqwest::dns::Addrs)
        })
    }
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

    fn client(self) -> Result<reqwest::Client, FetchError> {
        let (https, policy) = (self.https, self.policy);
        let redirections = reqwest::redirect::Policy::custom(move |attempt| {
            match redirection_allowed(attempt.url(), attempt.previous().len(), https, policy) {
                Ok(()) => attempt.follow(),
                Err(error) => attempt.error(error),
            }
        });
        reqwest::Client::builder()
            .https_only(https)
            .no_proxy()
            .redirect(redirections)
            .dns_resolver(Arc::new(PublicResolver { policy }))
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

/// Our refusal, if the error of reqwest carries one (resolver,
/// redirection), else the error and its causes, without the address.
fn reason(error: reqwest::Error) -> FetchError {
    let mut causes = Vec::new();
    let error = error.without_url();
    let mut source: Option<&(dyn std::error::Error + 'static)> = Some(&error);
    while let Some(cause) = source {
        if let Some(refusal) = cause.downcast_ref::<FetchError>() {
            return refusal.clone();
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

    #[test]
    fn adresses_publiques() {
        let v4 = |a, b, c, d| IpAddr::V4(Ipv4Addr::new(a, b, c, d));
        // Built from their bytes: the public export refuses private
        // addresses written in full.
        for private in [
            v4(127, 0, 0, 1),
            v4(127, 8, 9, 10),
            v4(10, 1, 2, 3),
            v4(172, 16, 0, 1),
            v4(172, 31, 255, 254),
            v4(192, 168, 1, 20),
            v4(169, 254, 169, 254),
            v4(0, 0, 0, 0),
            v4(0, 1, 2, 3),
            v4(100, 64, 0, 1),
            v4(100, 127, 255, 1),
            v4(192, 0, 0, 8),
            v4(192, 0, 2, 1),
            v4(198, 18, 0, 1),
            v4(198, 51, 100, 7),
            v4(203, 0, 113, 9),
            v4(224, 0, 0, 251),
            v4(240, 0, 0, 1),
            v4(255, 255, 255, 255),
        ] {
            assert!(!is_public(private), "{private}");
        }
        for public in [
            v4(1, 1, 1, 1),
            v4(9, 9, 9, 9),
            v4(100, 128, 0, 1),
            v4(172, 32, 0, 1),
            v4(193, 51, 24, 1),
        ] {
            assert!(is_public(public), "{public}");
        }
        let v6 = |segments: [u16; 8]| IpAddr::V6(Ipv6Addr::from(segments));
        for private in [
            v6([0, 0, 0, 0, 0, 0, 0, 1]),
            v6([0; 8]),
            v6([0xfd12, 0x3456, 0, 0, 0, 0, 0, 1]),
            v6([0xfc00, 0, 0, 0, 0, 0, 0, 1]),
            v6([0xfe80, 0, 0, 0, 0, 0, 0, 1]),
            v6([0xfec0, 0, 0, 0, 0, 0, 0, 1]),
            v6([0xff02, 0, 0, 0, 0, 0, 0, 1]),
            v6([0x2001, 0xdb8, 0, 0, 0, 0, 0, 1]),
            v6([0x100, 0, 0, 0, 0, 0, 0, 1]),
            // An address of the local network mapped in IPv6, the loopback
            // in the deprecated IPv4-compatible form, a private address
            // behind NAT64, and the 6to4 prefix of a local address.
            v6([0, 0, 0, 0, 0, 0xffff, 0xc0a8, 0x0114]),
            v6([0, 0, 0, 0, 0, 0, 0x7f00, 1]),
            v6([0x64, 0xff9b, 0, 0, 0, 0, 0x0a00, 1]),
            v6([0x2002, 0xc0a8, 0x0114, 0, 0, 0, 0, 1]),
            // Teredo, ORCHID, local-use NAT64, and a translated local
            // address (::ffff:0:a.b.c.d).
            v6([0x2001, 0, 0x4136, 0xe378, 0x8000, 0x63bf, 0x3fff, 0xfdd2]),
            v6([0x2001, 0x10, 0, 0, 0, 0, 0, 1]),
            v6([0x2001, 0x1f, 0, 0, 0, 0, 0, 1]),
            v6([0x64, 0xff9b, 1, 0, 0, 0, 0x0101, 0x0101]),
            v6([0, 0, 0, 0, 0xffff, 0, 0xc0a8, 0x0114]),
        ] {
            assert!(!is_public(private), "{private}");
        }
        for public in [
            v6([0x2a01, 0xcb00, 0, 0, 0, 0, 0, 1]),
            v6([0, 0, 0, 0, 0, 0xffff, 0x0101, 0x0101]),
            v6([0x64, 0xff9b, 0, 0, 0, 0, 0x0101, 0x0101]),
            v6([0, 0, 0, 0, 0xffff, 0, 0x0101, 0x0101]),
            v6([0x2001, 0x20, 0, 0, 0, 0, 0, 1]),
            v6([0x2001, 0x4860, 0, 0, 0, 0, 0, 0x8888]),
        ] {
            assert!(is_public(public), "{public}");
        }
    }

    /// The addresses of the rabbit's own interfaces: refused, the local
    /// network allowed or not; those of other machines are not its own.
    #[test]
    fn adresses_du_lapin() {
        let v4 = |a, b, c, d| IpAddr::V4(Ipv4Addr::new(a, b, c, d));
        assert!(is_own(v4(127, 0, 0, 1)));
        assert!(is_own(IpAddr::V6(Ipv6Addr::from([
            0, 0, 0, 0, 0, 0xffff, 0x7f00, 1
        ]))));
        for other in [v4(192, 0, 2, 1), v4(198, 51, 100, 7), v4(1, 1, 1, 1)] {
            assert!(!is_own(other), "{other}");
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
            assert!(is_own(local), "{local}");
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
