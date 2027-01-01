//! The address of the rabbit on the Internet: that of the home box, as a
//! STUN server sees it, shown by nabweb-rs (the section State of the System
//! page, 1.21) and said by nabz (`/etat`, 1.22). One Binding request over
//! UDP (RFC 8489, which replaces RFC 5389; the same message), written here:
//! a header of 20 bytes, no attribute; the answer must be a Binding success
//! with the same transaction, its lengths right, and an XOR-MAPPED-ADDRESS
//! (IPv4 or IPv6). Any other datagram is skipped, and the request sent once
//! more halfway through the wait (UDP may lose it). Asked only when the
//! page opens (its card) or `/etat` is sent, kept [`KEPT_FOR`] (a failure
//! [`FAILED_FOR`]) by each process: nothing in the background, no HTTP.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow};
use tokio::net::UdpSocket;

/// The longest wait for an answer, the name of the server resolved
/// included.
pub const TIMEOUT: Duration = Duration::from_secs(2);
/// How long an address found is kept: the page opened again, or `/etat`
/// sent again, within that time asks nothing.
pub const KEPT_FOR: Duration = Duration::from_secs(10 * 60);
/// How long a failure is kept: several tabs opened offline (or `/etat`
/// sent several times) do not wait for [`TIMEOUT`] one after the other, and
/// the page reloaded (or `/etat` sent) later asks again.
pub const FAILED_FOR: Duration = Duration::from_secs(30);

const MAGIC_COOKIE: u32 = 0x2112_A442;
const BINDING_REQUEST: u16 = 0x0001;
const BINDING_SUCCESS: u16 = 0x0101;
const XOR_MAPPED_ADDRESS: u16 = 0x0020;
const HEADER: usize = 20;
const IPV4: u8 = 0x01;
const IPV6: u8 = 0x02;
/// Larger than any answer to a Binding request: a datagram cut to this
/// size no longer matches its length, so it is refused.
const MAX_ANSWER: usize = 1024;

/// The last answer (an address, or `None` when none was found), and when.
#[derive(Debug, Default)]
pub struct Cache(tokio::sync::Mutex<Option<(Instant, Option<IpAddr>)>>);

impl Cache {
    /// The address of the rabbit on the Internet: the answer kept, or asked
    /// of `server` now (one request at a time: a second page, or a second
    /// `/etat`, waits for the answer of the first, then reads it). `None` if
    /// not found, logged.
    pub async fn address(&self, server: &str, timeout: Duration) -> Option<IpAddr> {
        self.address_at(server, timeout, Instant::now()).await
    }

    async fn address_at(&self, server: &str, timeout: Duration, now: Instant) -> Option<IpAddr> {
        let mut kept = self.0.lock().await;
        if let Some((at, address)) = *kept {
            let kept_for = if address.is_some() {
                KEPT_FOR
            } else {
                FAILED_FOR
            };
            if now.saturating_duration_since(at) < kept_for {
                return address;
            }
        }
        let address = ask(server, timeout)
            .await
            .inspect_err(|error| tracing::info!("address on the Internet not found: {error:#}"))
            .ok();
        *kept = Some((now, address));
        address
    }
}

/// Asks `server` (`name:port`, its first IPv4 address) the address it sees,
/// within `timeout`.
async fn ask(server: &str, timeout: Duration) -> Result<IpAddr> {
    let resend_at = tokio::time::Instant::now() + timeout / 2;
    tokio::time::timeout(timeout, exchange(server, resend_at))
        .await
        .map_err(|_| anyhow!("{server}: no answer it could read within {timeout:?}"))?
}

/// Sends the request, and once more at `resend_at` without an answer yet.
async fn exchange(server: &str, resend_at: tokio::time::Instant) -> Result<IpAddr> {
    let address = tokio::net::lookup_host(server)
        .await?
        .find(SocketAddr::is_ipv4)
        .with_context(|| format!("{server}: no IPv4 address"))?;
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await?;
    // Connected: only the datagrams of the server are received.
    socket.connect(address).await?;
    let mut transaction = [0; 12];
    getrandom::fill(&mut transaction).map_err(|error| anyhow!("random: {error}"))?;
    let request = request(&transaction);
    socket.send(&request).await?;
    if let Ok(answer) = tokio::time::timeout_at(resend_at, read_answer(&socket, &transaction)).await
    {
        return answer;
    }
    // The same transaction: an answer to either request is good.
    socket.send(&request).await?;
    read_answer(&socket, &transaction).await
}

/// The first datagram that answers the request of `transaction`; the others
/// (late, stray, malformed) are skipped.
async fn read_answer(socket: &UdpSocket, transaction: &[u8; 12]) -> Result<IpAddr> {
    let mut datagram = [0; MAX_ANSWER];
    loop {
        let length = socket.recv(&mut datagram).await?;
        if let Some(address) = parse(&datagram[..length], transaction) {
            return Ok(address);
        }
    }
}

/// A Binding request: its type, no attribute, the magic cookie, the
/// transaction.
fn request(transaction: &[u8; 12]) -> [u8; HEADER] {
    let mut request = [0; HEADER];
    request[..2].copy_from_slice(&BINDING_REQUEST.to_be_bytes());
    request[4..8].copy_from_slice(&MAGIC_COOKIE.to_be_bytes());
    request[8..].copy_from_slice(transaction);
    request
}

/// The address of the first XOR-MAPPED-ADDRESS of the answer to the
/// request of `transaction`; `None` for any other datagram: not a Binding
/// success, another cookie or transaction, a length that is not the one of
/// the datagram (or not a multiple of 4), an attribute cut, no
/// XOR-MAPPED-ADDRESS (the old MAPPED-ADDRESS is not read), an unknown
/// family. The other attributes are skipped.
fn parse(answer: &[u8], transaction: &[u8; 12]) -> Option<IpAddr> {
    let (header, mut attributes) = answer.split_at_checked(HEADER)?;
    let kind = u16::from_be_bytes([header[0], header[1]]);
    let length = usize::from(u16::from_be_bytes([header[2], header[3]]));
    let cookie = u32::from_be_bytes([header[4], header[5], header[6], header[7]]);
    if kind != BINDING_SUCCESS
        || length != attributes.len()
        || !length.is_multiple_of(4)
        || cookie != MAGIC_COOKIE
        || header[8..] != transaction[..]
    {
        return None;
    }
    while !attributes.is_empty() {
        let (head, rest) = attributes.split_at_checked(4)?;
        let kind = u16::from_be_bytes([head[0], head[1]]);
        let length = usize::from(u16::from_be_bytes([head[2], head[3]]));
        // Each value is padded to a multiple of 4 bytes.
        let (value, next) = rest.split_at_checked(length.next_multiple_of(4))?;
        if kind == XOR_MAPPED_ADDRESS {
            return xor_mapped(&value[..length], transaction);
        }
        attributes = next;
    }
    None
}

/// The address of an XOR-MAPPED-ADDRESS: a reserved byte, the family, the
/// port (not read), the address XORed with the cookie (IPv4) or with the
/// cookie then the transaction (IPv6).
fn xor_mapped(value: &[u8], transaction: &[u8; 12]) -> Option<IpAddr> {
    let [_, family, _, _, address @ ..] = value else {
        return None;
    };
    let mut key = [0; 16];
    key[..4].copy_from_slice(&MAGIC_COOKIE.to_be_bytes());
    key[4..].copy_from_slice(transaction);
    let mut bytes = [0; 16];
    for (byte, (masked, mask)) in bytes.iter_mut().zip(address.iter().zip(key)) {
        *byte = masked ^ mask;
    }
    match (*family, address.len()) {
        (IPV4, 4) => Some(Ipv4Addr::new(bytes[0], bytes[1], bytes[2], bytes[3]).into()),
        (IPV6, 16) => Some(Ipv6Addr::from(bytes).into()),
        _ => None,
    }
}

/// A fake STUN server for the tests (those of nabweb-rs and nabz too, with
/// the feature `test-support`), and the sample answers of RFC 5769.
#[cfg(any(test, feature = "test-support"))]
pub mod fake {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// The transaction and the XOR-MAPPED-ADDRESS of the sample answers of
    /// RFC 5769 (2.2, 2.3): 192.0.2.1 and 2001:db8:1234:5678:11:2233:4455:6677,
    /// port 32853.
    pub const TRANSACTION: [u8; 12] = [
        0xb7, 0xe7, 0xa7, 0x01, 0xbc, 0x34, 0xd6, 0x86, 0xfa, 0x87, 0xdf, 0xae,
    ];
    pub const XOR_IPV4: [u8; 12] = [
        0x00, 0x20, 0x00, 0x08, 0x00, 0x01, 0xa1, 0x47, 0xe1, 0x12, 0xa6, 0x43,
    ];
    pub const XOR_IPV6: [u8; 24] = [
        0x00, 0x20, 0x00, 0x14, 0x00, 0x02, 0xa1, 0x47, 0x01, 0x13, 0xa9, 0xfa, 0xa5, 0xd3, 0xf1,
        0x79, 0xbc, 0x25, 0xf4, 0xb5, 0xbe, 0xd2, 0xb9, 0xd9,
    ];
    /// A SOFTWARE attribute of 5 bytes, padded to 8: skipped.
    pub const SOFTWARE: [u8; 12] = [
        0x80, 0x22, 0x00, 0x05, b't', b'e', b's', b't', b's', 0, 0, 0,
    ];
    /// MAPPED-ADDRESS 192.0.2.1:32853, not XORed: the old attribute.
    pub const MAPPED: [u8; 12] = [0x00, 0x01, 0x00, 0x08, 0x00, 0x01, 0x80, 0x55, 192, 0, 2, 1];

    /// A Binding success for `transaction`, with `attributes`.
    pub fn answer(transaction: &[u8; 12], attributes: &[u8]) -> Vec<u8> {
        let mut answer = request(transaction).to_vec();
        answer[..2].copy_from_slice(&BINDING_SUCCESS.to_be_bytes());
        // The attributes of the tests are short.
        let length = attributes.len() as u16;
        answer[2..4].copy_from_slice(&length.to_be_bytes());
        answer.extend_from_slice(attributes);
        answer
    }

    pub const SAMPLE_V4: IpAddr = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1));

    /// What a [`FakeServer`] does with a Binding request.
    #[derive(Clone, Copy, PartialEq)]
    pub enum Fake {
        /// Answers each with XOR-MAPPED-ADDRESS 192.0.2.1 for its
        /// transaction.
        Answers,
        /// Sends first the answer to another transaction, then the good one.
        StrayFirst,
        /// Ignores the first request (lost on the way), answers the next.
        DeafOnce,
        /// Reads them and never answers.
        Silent,
    }

    /// A fake STUN server on 127.0.0.1, doing [`Fake`]; counts the
    /// datagrams.
    pub struct FakeServer {
        pub address: String,
        pub requests: Arc<AtomicUsize>,
    }

    impl FakeServer {
        pub async fn start(fake: Fake) -> Result<FakeServer> {
            let socket = UdpSocket::bind("127.0.0.1:0").await?;
            let address = socket.local_addr()?.to_string();
            let requests = Arc::new(AtomicUsize::new(0));
            let counted = Arc::clone(&requests);
            tokio::spawn(async move {
                let mut request = [0; MAX_ANSWER];
                while let Ok((length, from)) = socket.recv_from(&mut request).await {
                    let before = counted.fetch_add(1, Ordering::SeqCst);
                    let Ok(transaction) = <[u8; 12]>::try_from(&request[8..HEADER]) else {
                        continue;
                    };
                    let answers = match fake {
                        Fake::Silent => false,
                        Fake::DeafOnce => before > 0,
                        Fake::Answers | Fake::StrayFirst => true,
                    };
                    if !answers || request[..length] != super::request(&transaction) {
                        continue;
                    }
                    if fake == Fake::StrayFirst {
                        let _ = socket.send_to(&answer(&[0; 12], &XOR_IPV4), from).await;
                    }
                    let _ = socket.send_to(&answer(&transaction, &XOR_IPV4), from).await;
                }
            });
            Ok(FakeServer { address, requests })
        }

        pub fn requests(&self) -> usize {
            self.requests.load(Ordering::SeqCst)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fake::*;
    use super::*;

    #[test]
    fn request_of_twenty_bytes() {
        let request = request(&TRANSACTION);
        assert_eq!(
            request[..8],
            [0x00, 0x01, 0x00, 0x00, 0x21, 0x12, 0xa4, 0x42]
        );
        assert_eq!(request[8..], TRANSACTION);
    }

    /// The answers of RFC 5769, other attributes before and after.
    #[test]
    fn good_answers() -> Result<()> {
        let v6: IpAddr = "2001:db8:1234:5678:11:2233:4455:6677".parse()?;
        assert_eq!(
            parse(&answer(&TRANSACTION, &XOR_IPV4), &TRANSACTION),
            Some(SAMPLE_V4)
        );
        let mut attributes = [&SOFTWARE[..], &MAPPED, &XOR_IPV6, &SOFTWARE].concat();
        assert_eq!(
            parse(&answer(&TRANSACTION, &attributes), &TRANSACTION),
            Some(v6)
        );
        // Only the first XOR-MAPPED-ADDRESS counts.
        attributes.extend_from_slice(&XOR_IPV4);
        assert_eq!(
            parse(&answer(&TRANSACTION, &attributes), &TRANSACTION),
            Some(v6)
        );
        Ok(())
    }

    /// Everything else is refused.
    #[test]
    fn bad_answers() {
        let good = answer(&TRANSACTION, &XOR_IPV4);
        let changed = |at: usize, value: u8| {
            let mut bad = good.clone();
            bad[at] = value;
            bad
        };
        let refused = [
            ("empty", Vec::new()),
            ("header cut", good[..19].to_vec()),
            ("a request", changed(0, 0x00)),
            ("an error", changed(1, 0x11)),
            ("another cookie", changed(7, 0x43)),
            ("another transaction", changed(19, 0xaf)),
            ("length too long", changed(3, 16)),
            ("length too short", changed(3, 8)),
            (
                "datagram longer than its length",
                [&good[..], &[0; 4]].concat(),
            ),
            (
                "length not a multiple of 4",
                answer(&TRANSACTION, &[&XOR_IPV4[..], &[0]].concat()),
            ),
            ("attribute cut", answer(&TRANSACTION, &XOR_IPV4[..8])),
            (
                "attribute without its value",
                answer(&TRANSACTION, &[&SOFTWARE[..], &XOR_IPV4[..4]].concat()),
            ),
            ("MAPPED-ADDRESS only", answer(&TRANSACTION, &MAPPED)),
            ("no attribute", answer(&TRANSACTION, &[])),
            ("unknown family", changed(HEADER + 5, 0x03)),
            (
                "IPv4 family, IPv6 length",
                answer(
                    &TRANSACTION,
                    &[&XOR_IPV6[..5], &[IPV4], &XOR_IPV6[6..]].concat(),
                ),
            ),
            (
                "IPv4 with 4 more bytes",
                answer(
                    &TRANSACTION,
                    &[&[0x00, 0x20, 0x00, 0x0c][..], &XOR_IPV4[4..], &[0; 4]].concat(),
                ),
            ),
        ];
        for (case, datagram) in refused {
            assert_eq!(parse(&datagram, &TRANSACTION), None, "{case}");
        }
    }

    /// An answer from the fake server, a random transaction each time.
    #[tokio::test]
    async fn asked_of_a_server() -> Result<()> {
        let server = FakeServer::start(Fake::Answers).await?;
        assert_eq!(ask(&server.address, TIMEOUT).await?, SAMPLE_V4);
        assert_eq!(ask(&server.address, TIMEOUT).await?, SAMPLE_V4);
        assert_eq!(server.requests(), 2);
        Ok(())
    }

    /// A stray datagram before the answer: skipped, the answer read.
    #[tokio::test]
    async fn stray_datagram_skipped() -> Result<()> {
        let server = FakeServer::start(Fake::StrayFirst).await?;
        assert_eq!(ask(&server.address, TIMEOUT).await?, SAMPLE_V4);
        assert_eq!(server.requests(), 1);
        Ok(())
    }

    /// The first request lost: sent again halfway through the wait, and
    /// answered before the end.
    #[tokio::test]
    async fn request_sent_again() -> Result<()> {
        let server = FakeServer::start(Fake::DeafOnce).await?;
        let wait = Duration::from_millis(400);
        let started = Instant::now();
        assert_eq!(ask(&server.address, wait).await?, SAMPLE_V4);
        let elapsed = started.elapsed();
        assert!(elapsed >= wait / 2 && elapsed < wait, "{elapsed:?}");
        assert_eq!(server.requests(), 2);
        Ok(())
    }

    /// A server that does not answer: the request sent twice, given up
    /// after the timeout, not much later.
    #[tokio::test]
    async fn timeout() -> Result<()> {
        let server = FakeServer::start(Fake::Silent).await?;
        let started = Instant::now();
        let wait = Duration::from_millis(300);
        let answer = ask(&server.address, wait).await;
        let elapsed = started.elapsed();
        assert!(
            answer
                .as_ref()
                .is_err_and(|error| format!("{error:#}").contains("no answer")),
            "{answer:?}"
        );
        assert!(elapsed >= wait && elapsed < wait * 4, "{elapsed:?}");
        assert_eq!(server.requests(), 2);
        Ok(())
    }

    /// An address kept [`KEPT_FOR`]: asked again only after; a failure
    /// kept [`FAILED_FOR`], then asked again.
    #[tokio::test]
    async fn answers_kept() -> Result<()> {
        let server = FakeServer::start(Fake::Answers).await?;
        let cache = Cache::default();
        let expected = Some(SAMPLE_V4);
        let start = Instant::now();
        let at = |after: Duration| start + after;
        assert_eq!(
            cache.address_at(&server.address, TIMEOUT, start).await,
            expected
        );
        let almost = KEPT_FOR - Duration::from_secs(1);
        assert_eq!(
            cache.address_at(&server.address, TIMEOUT, at(almost)).await,
            expected
        );
        assert_eq!(server.requests(), 1);
        assert_eq!(
            cache
                .address_at(&server.address, TIMEOUT, at(KEPT_FOR))
                .await,
            expected
        );
        assert_eq!(server.requests(), 2);
        let silent = FakeServer::start(Fake::Silent).await?;
        let wait = Duration::from_millis(100);
        let failed = at(3 * KEPT_FOR);
        assert_eq!(cache.address_at(&silent.address, wait, failed).await, None);
        // The request and its second sending.
        assert_eq!(silent.requests(), 2);
        let almost = failed + FAILED_FOR - Duration::from_secs(1);
        assert_eq!(cache.address_at(&silent.address, wait, almost).await, None);
        assert_eq!(silent.requests(), 2, "the failure kept");
        assert_eq!(
            cache
                .address_at(&server.address, TIMEOUT, failed + FAILED_FOR)
                .await,
            expected
        );
        Ok(())
    }

    /// Five pages opened at once, the server silent: one waits for the
    /// timeout, the others read its failure at once.
    #[tokio::test]
    async fn simultaneous_pages_offline() -> Result<()> {
        let silent = FakeServer::start(Fake::Silent).await?;
        let cache = Cache::default();
        let wait = Duration::from_millis(300);
        let started = Instant::now();
        let page = || cache.address(&silent.address, wait);
        let addresses = tokio::join!(page(), page(), page(), page(), page());
        let elapsed = started.elapsed();
        assert_eq!(addresses, (None, None, None, None, None));
        assert!(elapsed < wait * 2, "{elapsed:?}");
        assert_eq!(silent.requests(), 2);
        Ok(())
    }

    /// A real server (`nabweb_settings::STUN_SERVER`), by hand only:
    /// `NABHTTP_ESSAI_STUN=stun.cloudflare.com:3478 cargo test -p nabhttp --
    /// --ignored real_server`. Without the variable it asks nothing: no test
    /// run with the ignored ones (`--include-ignored`) reaches a real server.
    #[tokio::test]
    #[ignore = "asks a real STUN server"]
    async fn real_server() -> Result<()> {
        if let Ok(server) = std::env::var("NABHTTP_ESSAI_STUN") {
            println!("{}", ask(&server, TIMEOUT).await?);
        }
        Ok(())
    }
}
