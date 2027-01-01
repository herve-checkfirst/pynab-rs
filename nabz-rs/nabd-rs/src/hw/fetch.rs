//! A sound read at an address (a radio, a chapter of a book, a sound sent
//! by a service): curl, as nobody, to addresses checked here (1.19).
//!
//! nabd-rs resolves the name itself, checks every address it gives with the
//! rule of nabz and nabweb-rs (`nabweb_settings::address`), and pins curl
//! to them (`--resolve`, for the name, the name with a final dot, and any
//! host). curl follows no redirection: nabd-rs reads the head of each
//! answer (`--include`) and follows a redirection itself, checked the same
//! way, [`MAX_REDIRECTIONS`] at most. A name of the Internet resolved again
//! when the radio plays, or a redirection, cannot lead to the house (DNS
//! rebinding).
//!
//! The rule ([`allows`]): never the rabbit itself; the local network only
//! if the owner asks ([`Reach::House`]) and the first host says so
//! (`is_house_host`: an IP address of the local network, a name such as
//! `nas.local`); otherwise the Internet only, at every name resolved and
//! every redirection. A third-party service never reaches the house, even
//! with an address of the house. The URL given to curl is the one read here
//! (WHATWG, as `url` reads it: `http://2130706433/` is 127.0.0.1), so that
//! curl cannot read another host in it. curl gets it on its standard input
//! (`--config -`), never on its command line, which any process can read
//! in /proc: the user and password an address may hold stay secret.
//!
//! A message resolves the names of its first streams as it starts
//! ([`resolve_ahead`]), while the ears move and the signature plays: each
//! stream of that message, after them, takes the addresses already found,
//! or waits for them from the start of the message, not from its own; the
//! addresses are checked then, as any others.

use std::fmt::Display;
use std::io::{self, Read, Write};
use std::net::{IpAddr, ToSocketAddrs};
use std::process::{ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use nabclient::curl::CurlFailure;
use nabweb_settings::address::{allowed, is_house_host};
use url::{Host, Url};

use super::sound::unprivileged;
use super::{Feeder, lock};

/// Who asks for a sound read at an address, so what it may reach.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Reach {
    /// The owner (nabz and its services): the house too, if the first host
    /// is of the house.
    House,
    /// A third-party service: the Internet only, whatever its address.
    #[default]
    Internet,
}

/// The most redirections followed, as `nabhttp::MAX_REDIRECTIONS` (nabd-rs
/// does not use nabhttp).
const MAX_REDIRECTIONS: usize = 5;
/// The longest head of an answer, in bytes.
const MAX_HEAD: usize = 16 * 1024;
/// The most informational heads (1xx) before the answer.
const MAX_INFORMATIONAL: usize = 8;
/// How often a wait looks at `stopped`.
const WAIT_STEP: Duration = Duration::from_millis(100);
/// The longest wait for the resolution of a name of a sound kept in the
/// cache (a chapter, an episode: tried again later): then, not resolved.
/// A stream has its own (`sound::STREAM_RESOLVE`).
pub const RESOLVE_TIMEOUT: Duration = Duration::from_secs(15);
/// The most names a message resolves ahead: those of its first streams (a
/// message plays one, a radio; a service may send thousands).
const AHEAD_PER_MESSAGE: usize = 2;
/// The most resolutions ahead pending at once, of all messages.
const AHEAD_MAX: usize = 8;
/// The stack of a thread that resolves a name: the resolver of the system
/// needs far less (glibc keeps its buffers on the stack up to 64 KiB).
const RESOLVER_STACK: usize = 256 * 1024;
/// The exit code of curl when it cannot resolve a name. nabd-rs gives the
/// same code when it cannot resolve one, so the cache tries again.
const UNRESOLVED: i32 = 6;

/// Options of curl for every sound read at an address: no configuration
/// file read (`-q`, first), http(s) only, no proxy (it would resolve the
/// names itself), no globbing of the URL, no redirection followed, the head
/// of the answer before its body, the URL on the standard input.
const CURL_OPTIONS: [&str; 10] = [
    "-q",
    "-sf",
    "--include",
    "--globoff",
    "--proto",
    "=http,https",
    "--noproxy",
    "*",
    "--config",
    "-",
];

/// The variables of the environment curl keeps: where its programs and its
/// certificates are. Nothing else (a proxy, a home with a `.curlrc`).
const CURL_ENVIRONMENT: [&str; 3] = ["PATH", "SSL_CERT_FILE", "SSL_CERT_DIR"];

/// curl answering: its body comes next on its output.
pub struct Answer {
    pub curl: Feeder,
    pub body: ChildStdout,
}

/// What [`open`] got.
pub enum Opened {
    Answer(Answer),
    /// curl ended before any answer (the network: refused, timed out, TLS),
    /// or the name could not be resolved (`UNRESOLVED`): the exit code.
    Ended(Option<i32>),
}

/// curl ended before any answer of a stream ([`Opened::Ended`]): its exit
/// code, in the answer of the sound (`nabclient::curl::FIELD`, for the
/// interface, which says it in words), and its meaning for the journal
/// ([`CurlFailure`]).
#[derive(Debug)]
pub struct CurlEnded(pub Option<i32>);

impl Display for CurlEnded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Some(code) = self.0 else {
            return f.write_str("curl ended before an answer: killed");
        };
        let meaning = match CurlFailure::of_code(code.into()) {
            Some(CurlFailure::Unresolved) => "name not found",
            Some(CurlFailure::Refused) => "connection refused",
            Some(CurlFailure::Http) => "HTTP error",
            Some(CurlFailure::TimedOut) => "timed out",
            Some(CurlFailure::Tls) => "secure connection refused",
            Some(CurlFailure::Empty) => "empty answer",
            Some(CurlFailure::Cut) => "connection cut",
            None => "see the exit codes of curl",
        };
        write!(f, "curl ended before an answer: code {code}, {meaning}")
    }
}

impl std::error::Error for CurlEnded {}

/// A name that does not resolve, or not in time.
#[derive(Debug)]
struct Unresolved;

impl Display for Unresolved {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("name not resolved")
    }
}

impl std::error::Error for Unresolved {}

/// Refuses `location` before anything is read there: not an http(s)
/// address, or of the house for [`Reach::Internet`].
pub fn check(location: &str, reach: Reach) -> Result<()> {
    first(location, reach).map(drop)
}

/// The address `location`, and whether it may lead to the house: the owner
/// asks, and its host is of the house.
fn first(location: &str, reach: Reach) -> Result<(Url, bool)> {
    let url = Url::parse(location).context("not an address")?;
    ensure_http(&url)?;
    let host = url.host_str().context("no host")?;
    let house = is_house_host(host);
    ensure!(!house || reach == Reach::House, "{host}: address refused");
    Ok((url, house))
}

fn ensure_http(url: &Url) -> Result<()> {
    ensure!(
        matches!(url.scheme(), "http" | "https"),
        "{}: not http(s)",
        url.scheme()
    );
    Ok(())
}

/// Starts curl on `location` for `reach` (`extra`: more options),
/// redirections followed here, every address checked ([`allows`]), its
/// names resolved within `resolution` from the start of the first one,
/// redirections included (ahead, if the message `ahead` started it:
/// [`resolve_ahead`]); a refused address, too many redirections or
/// `stopped` are errors.
pub fn open(
    location: &str,
    reach: Reach,
    resolution: Duration,
    ahead: Option<Ahead>,
    extra: &[&dyn Display],
    stopped: &dyn Fn() -> bool,
) -> Result<Opened> {
    let (mut url, house) = first(location, reach)?;
    let mut budget = Budget::new(ahead, resolution);
    for _ in 0..=MAX_REDIRECTIONS {
        ensure_http(&url)?;
        let pinned = match pin(&url, house, &mut budget, stopped) {
            Ok(pinned) => pinned,
            Err(error) if error.is::<Unresolved>() => return Ok(Opened::Ended(Some(UNRESOLVED))),
            Err(error) => return Err(error),
        };
        ensure!(!stopped(), "stopped");
        let (mut curl, mut body) = spawn(&url, &pinned, extra)?;
        let Some(head) = read_head(&mut body, stopped)? else {
            return Ok(Opened::Ended(curl.0.wait()?.code()));
        };
        let Some(next) = redirection(&head)? else {
            return Ok(Opened::Answer(Answer { curl, body }));
        };
        url = url.join(&next).context("redirection")?;
    }
    bail!("more than {MAX_REDIRECTIONS} redirections")
}

/// The command of curl, pinned to `pinned`, with `extra`; the URL comes on
/// its standard input ([`config`]).
fn command(pinned: &[String], extra: &[&dyn Display]) -> Command {
    let mut command = Command::new("curl");
    command
        .args(CURL_OPTIONS)
        .args(pinned)
        .args(extra.iter().map(ToString::to_string))
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped());
    for name in CURL_ENVIRONMENT {
        if let Some(value) = std::env::var_os(name) {
            command.env(name, value);
        }
    }
    command
}

/// The configuration curl reads on its standard input: the URL, between
/// quotes (a URL holds no control character: they are percent-encoded).
fn config(url: &Url) -> String {
    let quoted = url.as_str().replace('\\', "\\\\").replace('"', "\\\"");
    format!("url = \"{quoted}\"\n")
}

/// curl started on `url`, as nobody, and its output.
fn spawn(url: &Url, pinned: &[String], extra: &[&dyn Display]) -> Result<(Feeder, ChildStdout)> {
    let mut curl = Feeder(
        unprivileged(&mut command(pinned, extra))
            .spawn()
            .context("curl")?,
    );
    let mut input = curl.0.stdin.take().context("curl input")?;
    // curl already gone: its end says why.
    let _ = input.write_all(config(url).as_bytes());
    drop(input);
    let body = curl.0.stdout.take().context("curl output")?;
    Ok((curl, body))
}

/// The options that pin curl to the addresses of the host of `url`, all of
/// them allowed (none for an address written as such).
fn pin(
    url: &Url,
    house: bool,
    budget: &mut Budget,
    stopped: &dyn Fn() -> bool,
) -> Result<Vec<String>> {
    let port = url.port_or_known_default().context("no port")?;
    let host = url.host().context("no host")?;
    let (addresses, name) = match host {
        Host::Ipv4(v4) => (vec![IpAddr::V4(v4)], None),
        Host::Ipv6(v6) => (vec![IpAddr::V6(v6)], None),
        Host::Domain(name) => (resolve(name, port, budget, stopped)?, Some(name)),
    };
    checked(&addresses, house).with_context(|| format!("{host}: address refused"))?;
    let Some(name) = name else {
        return Ok(Vec::new());
    };
    let listed: Vec<String> = addresses
        .iter()
        .map(|address| match address {
            IpAddr::V4(v4) => v4.to_string(),
            IpAddr::V6(v6) => format!("[{v6}]"),
        })
        .collect();
    let listed = listed.join(",");
    // The name with and without a final dot, written out: a curl older
    // than 7.86 does not know the `*`.
    let name = name.trim_end_matches('.');
    Ok([name.to_owned(), format!("{name}."), "*".to_owned()]
        .into_iter()
        .flat_map(|host| ["--resolve".to_owned(), format!("{host}:{port}:{listed}")])
        .collect())
}

/// Refuses the addresses of a host if one of them is not allowed (whatever
/// order the server gives them in: curl may try any).
fn checked(addresses: &[IpAddr], house: bool) -> Result<()> {
    match addresses.iter().find(|address| !allows(**address, house)) {
        Some(refused) => bail!("{refused} refused"),
        None => Ok(()),
    }
}

/// Whether curl may connect to `address`: never the rabbit itself; the
/// local network only for a `house` address.
fn allows(address: IpAddr, house: bool) -> bool {
    // The servers of the tests listen on 127.0.0.1: the Internet there.
    #[cfg(test)]
    if address == IpAddr::V4(std::net::Ipv4Addr::LOCALHOST) {
        return true;
    }
    allowed(address, house)
}

/// The resolutions started ahead by one message ([`resolve_ahead`]): only
/// its own streams take them ([`open`]), never those of another message,
/// nor the cache.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ahead(u64);

/// A resolution started before its stream ([`resolve_ahead`]).
struct Pending {
    ahead: Ahead,
    name: String,
    port: u16,
    started: Instant,
    addresses: Receiver<io::Result<Vec<IpAddr>>>,
}

/// The resolutions started ahead, not yet taken by their stream.
static AHEAD: Mutex<Vec<Pending>> = Mutex::new(Vec::new());

/// The resolutions started ahead ([`AHEAD`]), without those of more than
/// [`RESOLVE_TIMEOUT`] ago (the stream did not come: a message stopped;
/// the thread of one still waiting for the system ends alone, when the
/// system gives up).
fn pending() -> MutexGuard<'static, Vec<Pending>> {
    let mut pending = lock(&AHEAD);
    pending.retain(|pending| pending.started.elapsed() < RESOLVE_TIMEOUT);
    pending
}

/// Starts resolving the names of `locations`, the streams of a message
/// about to play for `reach`, so that they are known when the streams
/// open: the first [`AHEAD_PER_MESSAGE`] names (a name counted once per
/// port), while fewer than [`AHEAD_MAX`] resolutions are pending (then,
/// none: each stream resolves its name as it opens). Anything but
/// http(s), or an address refused as such, is left alone ([`open`] says
/// why). Returns what the streams of the message give [`open`] to take
/// them.
pub fn resolve_ahead<'a>(locations: impl IntoIterator<Item = &'a str>, reach: Reach) -> Ahead {
    resolve_ahead_within(locations, reach, AHEAD_MAX)
}

/// [`resolve_ahead`], while fewer than `most` resolutions are pending.
fn resolve_ahead_within<'a>(
    locations: impl IntoIterator<Item = &'a str>,
    reach: Reach,
    most: usize,
) -> Ahead {
    static MESSAGES: AtomicU64 = AtomicU64::new(0);
    let ahead = Ahead(MESSAGES.fetch_add(1, Ordering::Relaxed));
    let mut names: Vec<(String, u16)> = Vec::new();
    for location in locations {
        if names.len() == AHEAD_PER_MESSAGE {
            break;
        }
        let Ok((url, _)) = first(location, reach) else {
            continue;
        };
        if let (Some(Host::Domain(name)), Some(port)) = (url.host(), url.port_or_known_default())
            && !names.iter().any(|named| named.0 == name && named.1 == port)
        {
            names.push((name.to_owned(), port));
        }
    }
    let mut pending = pending();
    for (name, port) in names {
        if pending.len() >= most {
            break;
        }
        let started = Instant::now();
        let Ok(addresses) = lookup_apart(&name, port) else {
            break; // no thread: resolved when the stream opens
        };
        pending.push(Pending {
            ahead,
            name,
            port,
            started,
            addresses,
        });
    }
    ahead
}

/// The resolution of `name` started ahead by the message `ahead`, if any:
/// when it started, and the receiver of its addresses.
fn take_ahead(
    ahead: Ahead,
    name: &str,
    port: u16,
) -> Option<(Instant, Receiver<io::Result<Vec<IpAddr>>>)> {
    let mut pending = pending();
    let index = pending
        .iter()
        .position(|entry| entry.ahead == ahead && entry.name == name && entry.port == port)?;
    let taken = pending.swap_remove(index);
    Some((taken.started, taken.addresses))
}

/// [`lookup`] in a thread of its own (the system cannot be stopped while
/// it resolves): the receiver of its addresses.
fn lookup_apart(name: &str, port: u16) -> Result<Receiver<io::Result<Vec<IpAddr>>>> {
    let (sender, receiver) = mpsc::channel();
    let owned = name.to_owned();
    std::thread::Builder::new()
        .name("resolve".to_owned())
        .stack_size(RESOLVER_STACK)
        .spawn(move || {
            let _ = sender.send(lookup(&owned, port));
        })
        .context("resolve")?;
    Ok(receiver)
}

/// How long the names of one [`open`] may take to resolve, its
/// redirections included: `within`, from the start of the first
/// resolution (ahead, if its message started one: [`resolve_ahead`]).
struct Budget {
    ahead: Option<Ahead>,
    within: Duration,
    deadline: Option<Instant>,
}

impl Budget {
    fn new(ahead: Option<Ahead>, within: Duration) -> Budget {
        Budget {
            ahead,
            within,
            deadline: None,
        }
    }
}

/// The addresses of `name`, as the system resolves it ([`lookup_apart`],
/// or the resolution started ahead), within what remains of `budget`: the
/// wait looks at `stopped` (at the end, its thread ends alone, its result
/// dropped). A resolution ahead that failed is followed by a fresh one,
/// if time remains (the Wi-Fi back since); one whose time was spent
/// before its stream opened (a long sound before it) gives only the
/// addresses it found, else the stream resolves its name, with a budget
/// of its own.
fn resolve(
    name: &str,
    port: u16,
    budget: &mut Budget,
    stopped: &dyn Fn() -> bool,
) -> Result<Vec<IpAddr>> {
    let now = Instant::now();
    let taken = budget.ahead.and_then(|ahead| take_ahead(ahead, name, port));
    let (started, mut receiver, mut again) = match taken {
        Some((started, receiver)) if now < started + budget.within => (started, receiver, true),
        Some((_, receiver)) => match receiver.try_recv() {
            Ok(Ok(addresses)) if !addresses.is_empty() => return Ok(addresses),
            _ => (now, lookup_apart(name, port)?, false),
        },
        None => (now, lookup_apart(name, port)?, false),
    };
    let deadline = *budget.deadline.get_or_insert(started + budget.within);
    loop {
        ensure!(!stopped(), "stopped");
        match receiver.recv_timeout(WAIT_STEP) {
            Ok(Ok(addresses)) if !addresses.is_empty() => return Ok(addresses),
            _ if Instant::now() >= deadline => return Err(Unresolved.into()),
            Err(RecvTimeoutError::Timeout) => {}
            // Failed ahead: once more, fresh.
            _ if again => {
                again = false;
                receiver = lookup_apart(name, port)?;
            }
            _ => return Err(Unresolved.into()),
        }
    }
}

fn lookup(name: &str, port: u16) -> io::Result<Vec<IpAddr>> {
    #[cfg(test)]
    if let Some(addresses) = tests::names(name) {
        return Ok(addresses);
    }
    Ok((name, port)
        .to_socket_addrs()?
        .map(|address| address.ip())
        .collect())
}

/// The head of the answer on curl's output, read byte by byte (the body
/// stays for the decoder), [`MAX_INFORMATIONAL`] informational heads (1xx)
/// skipped at most; None: curl ended before one.
fn read_head(output: &mut ChildStdout, stopped: &dyn Fn() -> bool) -> Result<Option<Vec<u8>>> {
    use rustix::event::{PollFd, PollFlags, Timespec, poll};
    let wait = Timespec::try_from(WAIT_STEP).context("wait")?;
    let mut head = Vec::new();
    let mut informational = 0;
    let mut byte = [0u8; 1];
    loop {
        ensure!(!stopped(), "stopped");
        let mut fds = [PollFd::new(&*output, PollFlags::IN)];
        match poll(&mut fds, Some(&wait)) {
            Ok(0) | Err(rustix::io::Errno::INTR) => continue,
            Ok(_) => {}
            Err(errno) => return Err(io::Error::from(errno)).context("waiting for curl"),
        }
        match output.read(&mut byte) {
            Ok(0) => return Ok(None),
            Ok(_) => head.push(byte[0]),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error).context("reading curl"),
        }
        ensure!(head.len() <= MAX_HEAD, "head too long");
        // An empty line ends the head, with or without its `\r`.
        if head.ends_with(b"\n\n") || head.ends_with(b"\n\r\n") {
            if matches!(status(&head), Some(100..=199)) {
                informational += 1;
                ensure!(
                    informational <= MAX_INFORMATIONAL,
                    "too many informational heads"
                );
                head.clear();
                continue;
            }
            return Ok(Some(head));
        }
    }
}

/// The status of a head: `HTTP/1.1 200 OK`, `HTTP/2 302`, or `ICY 200 OK`
/// (SHOUTcast).
fn status(head: &[u8]) -> Option<u16> {
    let line = head.split(|byte| *byte == b'\n').next()?;
    let mut words = std::str::from_utf8(line).ok()?.split_ascii_whitespace();
    let protocol = words.next()?;
    if !(protocol.starts_with("HTTP/") || protocol == "ICY") {
        return None;
    }
    words.next()?.parse().ok()
}

/// Where a head redirects (its first `Location`), if it is a redirection
/// (3xx); one without an address is an error (its body is no sound).
fn redirection(head: &[u8]) -> Result<Option<String>> {
    if !matches!(status(head), Some(300..=399)) {
        return Ok(None);
    }
    let location = String::from_utf8_lossy(head)
        .lines()
        .skip(1)
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.trim()
                .eq_ignore_ascii_case("location")
                .then(|| value.trim().to_owned())
        });
    match location {
        Some(location) if !location.is_empty() => Ok(Some(location)),
        _ => bail!("a redirection without an address"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::{Ipv4Addr, Ipv6Addr, TcpListener};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    /// An address of the house in the tests (10.0.2.0/24, written in
    /// pieces: the public export refuses private addresses in full).
    const HOUSE: Ipv4Addr = Ipv4Addr::new(10, 0, 2, 77);

    /// How long the names `*.lent.test` take to resolve.
    const SLOW: Duration = Duration::from_secs(3);
    /// How long the names `*.sourd.test` take not to resolve (a resolver
    /// that never answers: longer than any wait of the tests, the 7 s of
    /// a stream and their margin).
    const DEAF: Duration = Duration::from_secs(10);

    /// The names of the tests (no DNS there): `*.internet.test` lead to
    /// 127.0.0.1 (the Internet), `*.maison.test` to the house, `mixte.test`
    /// to both (one A record of the Internet, one of the house),
    /// `*.nulle-part.test` nowhere, `*.lent.test` to the Internet after
    /// [`SLOW`], `*.sourd.test` nowhere after [`DEAF`], `*.revenu.test`
    /// nowhere at its first resolution, to the Internet after (the Wi-Fi
    /// back).
    pub(super) fn names(name: &str) -> Option<Vec<IpAddr>> {
        let (house, internet) = (IpAddr::V4(HOUSE), IpAddr::V4(Ipv4Addr::LOCALHOST));
        let name = name.trim_end_matches('.');
        if name.ends_with(".internet.test") {
            Some(vec![internet])
        } else if name.ends_with(".maison.test") {
            Some(vec![house])
        } else if name == "mixte.test" {
            Some(vec![internet, house])
        } else if name.ends_with(".nulle-part.test") {
            Some(Vec::new())
        } else if name.ends_with(".lent.test") {
            std::thread::sleep(SLOW);
            Some(vec![internet])
        } else if name.ends_with(".sourd.test") {
            std::thread::sleep(DEAF);
            Some(Vec::new())
        } else if name.ends_with(".revenu.test") {
            static ASKED: Mutex<Vec<String>> = Mutex::new(Vec::new());
            let mut asked = super::super::lock(&ASKED);
            if asked.iter().any(|asked| asked == name) {
                Some(vec![internet])
            } else {
                asked.push(name.to_owned());
                Some(Vec::new())
            }
        } else {
            None
        }
    }

    /// The requests a test server received, each one up to its empty line.
    type Requests = Arc<Mutex<Vec<String>>>;

    /// A server that answers each request by `answer` (its path given),
    /// and keeps the requests; its port.
    fn serve(answer: fn(&str, u16) -> String) -> Result<(u16, Requests)> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let port = listener.local_addr()?.port();
        let requests = Requests::default();
        let served = Arc::clone(&requests);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut reader = BufReader::new(&stream);
                let mut request = String::new();
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
                        break;
                    }
                    request.push_str(&line);
                }
                let path = request
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or_default()
                    .to_owned();
                super::super::lock(&served).push(request);
                let _ = (&stream).write_all(answer(&path, port).as_bytes());
            }
        });
        Ok((port, requests))
    }

    fn count(requests: &Requests) -> usize {
        super::super::lock(requests).len()
    }

    fn redirect(to: &str) -> String {
        format!("HTTP/1.1 302 Found\r\nLocation: {to}\r\nContent-Length: 0\r\n\r\n")
    }

    const SOUND: &str = "HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nson!";

    /// The paths of the test server: `/son` a sound, `/vers/<host>` a
    /// redirection to `/son` on that host (same port), `/infini` to itself,
    /// `/port/<port>` to `/son` on another port, `/relative` to `son`,
    /// `/sans-schema` to `//host:port/son`, `/precoce` an informational
    /// head first, `/sans-adresse` a redirection without a `Location`,
    /// `/vide` one with an empty `Location`, `/deux` with two of them (the
    /// first one counts), `/fichier` and `/ftp` to other protocols.
    fn answers(path: &str, port: u16) -> String {
        if let Some(host) = path.strip_prefix("/vers/") {
            return redirect(&format!("http://{host}:{port}/son"));
        }
        if let Some(other) = path.strip_prefix("/port/") {
            return redirect(&format!("http://radio.internet.test:{other}/son"));
        }
        match path {
            "/son" => SOUND.to_owned(),
            "/precoce" => format!("HTTP/1.1 103 Early Hints\r\nLink: </a>\r\n\r\n{SOUND}"),
            "/infini" => redirect("/infini"),
            "/relative" => redirect("son"),
            "/sans-schema" => redirect(&format!("//radio.internet.test:{port}/son")),
            "/sans-schema-maison" => redirect(&format!("//{HOUSE}:{port}/son")),
            "/vide" => redirect(""),
            "/fichier" => redirect("file:///etc/passwd"),
            "/ftp" => redirect("ftp://radio.internet.test/son"),
            "/sans-adresse" => "HTTP/1.1 302 Found\r\nContent-Length: 4\r\n\r\nson!".to_owned(),
            "/deux" => {
                "HTTP/1.1 302 Found\r\nLocation: /son\r\nLocation: /infini\r\n\r\n".to_owned()
            }
            _ => "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_owned(),
        }
    }

    /// The body read at `location` for `reach`, or the error.
    fn body_for(location: &str, reach: Reach) -> Result<Vec<u8>> {
        match open(location, reach, RESOLVE_TIMEOUT, None, &[], &|| false)? {
            Opened::Answer(mut answer) => {
                let mut body = Vec::new();
                answer.body.read_to_end(&mut body)?;
                answer.curl.0.wait()?;
                Ok(body)
            }
            Opened::Ended(code) => bail!("ended: {code:?}"),
        }
    }

    /// The body read at `location` for the owner.
    fn body(location: &str) -> Result<Vec<u8>> {
        body_for(location, Reach::House)
    }

    /// Whether reading `location` for `reach` fails with `refusal`.
    fn refused_for(location: &str, reach: Reach, refusal: &str) -> bool {
        body_for(location, reach).is_err_and(|error| format!("{error:#}").contains(refusal))
    }

    /// A name of the Internet pinned to its address (curl cannot resolve
    /// `.test` itself), with a final dot too; redirections followed, a
    /// relative one too; informational heads skipped. Some versions of curl
    /// take an answer `ICY 200 OK` for HTTP/0.9 and refuse it, as before
    /// 1.19; [`tetes`] reads its status line.
    #[test]
    fn suit_internet() -> Result<()> {
        let (port, _) = serve(answers)?;
        for path in [
            "/son",
            "/vers/radio.internet.test",
            "/relative",
            "/precoce",
            "/deux",
        ] {
            for host in ["radio.internet.test", "radio.internet.test."] {
                let location = format!("http://{host}:{port}{path}");
                assert_eq!(body(&location)?, b"son!", "{location}");
            }
        }
        Ok(())
    }

    /// A name of the Internet never leads home: resolved to the house, one
    /// of its addresses of the house, a redirection to the house (by its
    /// address, written in any form, without a scheme, or by a name):
    /// refused before any connection there.
    #[test]
    fn internet_jamais_maison() -> Result<()> {
        let (port, requests) = serve(answers)?;
        let internet = |path: &str| format!("http://radio.internet.test:{port}{path}");
        for location in [
            format!("http://radio.maison.test:{port}/son"),
            format!("http://mixte.test:{port}/son"),
            internet(&format!("/vers/{HOUSE}")),
            internet("/vers/[::ffff:a00:24d]"),
            internet("/vers/0x0a.0.2.77"),
            internet("/vers/167772749"),
            internet("/vers/radio.maison.test"),
        ] {
            assert!(
                refused_for(&location, Reach::House, "refused"),
                "{location}"
            );
        }
        // The redirections only were served, never the house.
        assert_eq!(count(&requests), 5);
        Ok(())
    }

    /// A third-party service never reaches the house, not even by an
    /// address of the house written as such, nor by a name of the house:
    /// refused before any resolution, before curl.
    #[test]
    fn service_tiers_jamais_maison() {
        for location in [
            format!("http://{HOUSE}:8000/flux"),
            "http://[::ffff:a00:24d]/flux".to_owned(),
            "http://nas.local/flux".to_owned(),
            "http://nas/flux".to_owned(),
        ] {
            assert!(
                refused_for(&location, Reach::Internet, "address refused"),
                "{location}"
            );
            assert!(check(&location, Reach::Internet).is_err(), "{location}");
            assert!(check(&location, Reach::House).is_ok(), "{location}");
        }
        assert!(check("https://radio.example.org/flux", Reach::Internet).is_ok());
    }

    /// The edges of a redirection: without a scheme (`//host`, judged as
    /// any), to another port, to another protocol, without an address or
    /// with an empty one (refused, its body never played); an address
    /// without a scheme is none.
    #[test]
    fn tetes_limites() -> Result<()> {
        let (port, _) = serve(answers)?;
        let (other, _) = serve(answers)?;
        let at = |path: &str| format!("http://radio.internet.test:{port}{path}");
        for path in ["/sans-schema", &format!("/port/{other}")] {
            assert_eq!(body(&at(path))?, b"son!", "{path}");
        }
        for (path, refusal) in [
            ("/sans-schema-maison", "refused"),
            ("/fichier", "not http(s)"),
            ("/ftp", "not http(s)"),
            ("/vide", "without an address"),
            ("/sans-adresse", "without an address"),
        ] {
            assert!(refused_for(&at(path), Reach::House, refusal), "{path}");
        }
        assert!(refused_for(
            "//radio.internet.test/son",
            Reach::House,
            "not an address"
        ));
        Ok(())
    }

    /// A head too long, too many informational heads: refused.
    #[test]
    fn tetes_trop_longues() -> Result<()> {
        let (port, _) = serve(|path, _| match path {
            "/longue" => format!(
                "HTTP/1.1 200 OK\r\nX: {}\r\n\r\nson!",
                "a".repeat(17 * 1024)
            ),
            _ => format!(
                "{}{SOUND}",
                "HTTP/1.1 103 Early Hints\r\nLink: </a>\r\n\r\n".repeat(200)
            ),
        })?;
        let at = |path: &str| format!("http://radio.internet.test:{port}{path}");
        assert!(refused_for(&at("/longue"), Reach::House, "head too long"));
        assert!(refused_for(
            &at("/precoces"),
            Reach::House,
            "too many informational heads"
        ));
        Ok(())
    }

    /// Too many redirections, another protocol, a name that does not
    /// resolve, nothing listening, a server error.
    #[test]
    fn echecs() -> Result<()> {
        let (port, requests) = serve(answers)?;
        let infinite = format!("http://radio.internet.test:{port}/infini");
        assert!(body(&infinite).is_err());
        assert_eq!(count(&requests), MAX_REDIRECTIONS + 1);
        assert!(body("ftp://radio.internet.test/son").is_err());
        assert!(matches!(
            open(
                "http://radio.nulle-part.test/son",
                Reach::House,
                RESOLVE_TIMEOUT,
                None,
                &[],
                &|| false
            )?,
            Opened::Ended(Some(UNRESOLVED))
        ));
        assert!(matches!(
            open(
                "http://127.0.0.1:9/son",
                Reach::House,
                RESOLVE_TIMEOUT,
                None,
                &[],
                &|| false
            )?,
            Opened::Ended(Some(7))
        ));
        // curl -f: the head, then no body.
        assert_eq!(
            body(&format!("http://radio.internet.test:{port}/absent"))?,
            b""
        );
        assert!(
            open(&infinite, Reach::House, RESOLVE_TIMEOUT, None, &[], &|| {
                true
            })
            .is_err()
        );
        Ok(())
    }

    /// Stopped while the system resolves a name: the end at once, without
    /// waiting for the resolution.
    #[test]
    fn arret_pendant_la_resolution() {
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = Arc::clone(&stop);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            stopping.store(true, Ordering::SeqCst);
        });
        let started = Instant::now();
        let opened = open(
            "http://radio.lent.test/son",
            Reach::House,
            RESOLVE_TIMEOUT,
            None,
            &[],
            &|| stop.load(Ordering::SeqCst),
        );
        assert!(opened.is_err_and(|error| error.to_string() == "stopped"));
        assert!(started.elapsed() < SLOW / 2, "{:?}", started.elapsed());
    }

    /// The budget of a sound kept in the cache, outside any message.
    fn ample() -> Budget {
        Budget::new(None, RESOLVE_TIMEOUT)
    }

    /// Whether `since` was between `low` and `high` ago.
    fn waited(since: Instant, low: Duration, high: Duration) -> bool {
        let waited = since.elapsed();
        low <= waited && waited < high
    }

    /// A resolution started ahead: taken by a stream of its message, which
    /// waits only for what remains of it, its limit counted from its
    /// start; never by another message, nor outside a message. Without
    /// one, the limit counts from the resolution of the stream. Each test
    /// its own names.
    #[test]
    fn resolution_en_avance() {
        let second = Duration::from_secs(1);
        let internet = vec![IpAddr::V4(Ipv4Addr::LOCALHOST)];
        let message = resolve_ahead(["http://avance.lent.test/flux"], Reach::House);
        std::thread::sleep(SLOW - second / 2);
        let started = Instant::now();
        let mut budget = Budget::new(Some(message), 2 * SLOW);
        let resolved = resolve("avance.lent.test", 80, &mut budget, &|| false);
        assert_eq!(resolved.ok(), Some(internet.clone()));
        assert!(waited(started, Duration::ZERO, 2 * second));
        // Not taken twice.
        assert!(take_ahead(message, "avance.lent.test", 80).is_none());
        // Each message its own; none outside a message.
        let first = resolve_ahead(["http://encore.internet.test/flux"], Reach::House);
        let other = resolve_ahead(["http://encore.internet.test/flux"], Reach::House);
        assert_ne!(first, other);
        let resolved = resolve("encore.internet.test", 80, &mut ample(), &|| false);
        assert_eq!(resolved.ok(), Some(internet));
        assert!(take_ahead(other, "encore.internet.test", 80).is_some());
        assert!(take_ahead(first, "encore.internet.test", 80).is_some());
        // A resolver that does not answer: given up at the limit from the
        // start ahead.
        let message = resolve_ahead(["https://avance.sourd.test/flux"], Reach::House);
        std::thread::sleep(second);
        let started = Instant::now();
        let mut budget = Budget::new(Some(message), 2 * second);
        let resolved = resolve("avance.sourd.test", 443, &mut budget, &|| false);
        assert!(resolved.is_err_and(|error| error.is::<Unresolved>()));
        assert!(waited(started, second / 2, 3 * second));
        // Without a resolution ahead: from its own start.
        let started = Instant::now();
        let mut budget = Budget::new(None, second);
        let resolved = resolve("seul.sourd.test", 443, &mut budget, &|| false);
        assert!(resolved.is_err_and(|error| error.is::<Unresolved>()));
        assert!(waited(started, second, 3 * second));
        // Of the house for a third-party service, not http(s): nothing
        // resolved ahead.
        let message = resolve_ahead(["http://nas.local/flux"], Reach::Internet);
        assert!(take_ahead(message, "nas.local", 80).is_none());
        let message = resolve_ahead(["ftp://avance.internet.test/flux"], Reach::House);
        assert!(take_ahead(message, "avance.internet.test", 21).is_none());
    }

    /// A message resolves ahead its first [`AHEAD_PER_MESSAGE`] names (a
    /// name counted once per port), whatever the number of its streams;
    /// none while [`AHEAD_MAX`] resolutions are pending.
    #[test]
    fn resolutions_en_avance_bornees() {
        let started = |message: Ahead| {
            pending()
                .iter()
                .filter(|pending| pending.ahead == message)
                .count()
        };
        let streams: Vec<String> = (0..1000)
            .map(|rank| format!("http://flux{rank}.borne.internet.test/flux"))
            .collect();
        let message = resolve_ahead(streams.iter().map(String::as_str), Reach::House);
        assert_eq!(started(message), AHEAD_PER_MESSAGE);
        assert!(take_ahead(message, "flux0.borne.internet.test", 80).is_some());
        assert!(take_ahead(message, "flux1.borne.internet.test", 80).is_some());
        let streams = [
            "http://meme.borne.internet.test/a",
            "http://meme.borne.internet.test/b",
            "https://meme.borne.internet.test/c",
            "http://autre.borne.internet.test/d",
        ];
        let message = resolve_ahead(streams, Reach::House);
        assert!(take_ahead(message, "meme.borne.internet.test", 80).is_some());
        assert!(take_ahead(message, "meme.borne.internet.test", 443).is_some());
        assert_eq!(started(message), 0);
        let full = resolve_ahead_within(["http://plein.borne.internet.test/f"], Reach::House, 0);
        assert_eq!(started(full), 0);
    }

    /// A resolution ahead that failed (no Wi-Fi yet), then a fresh one that
    /// finds the name, in time; one that found nothing before its time was
    /// spent, then the resolution of the stream, with a budget of its own.
    #[test]
    fn resolution_en_avance_ratee_puis_reprise() {
        let second = Duration::from_secs(1);
        let internet = Some(vec![IpAddr::V4(Ipv4Addr::LOCALHOST)]);
        let message = resolve_ahead(["http://wifi.revenu.test/flux"], Reach::House);
        std::thread::sleep(second / 2);
        let mut budget = Budget::new(Some(message), 5 * second);
        let resolved = resolve("wifi.revenu.test", 80, &mut budget, &|| false);
        assert_eq!(resolved.ok(), internet);
        let message = resolve_ahead(["http://tard.revenu.test/flux"], Reach::House);
        std::thread::sleep(second);
        let mut budget = Budget::new(Some(message), second / 2);
        let resolved = resolve("tard.revenu.test", 80, &mut budget, &|| false);
        assert_eq!(resolved.ok(), internet);
        // Nowhere again: given up at once, not tried without end.
        let message = resolve_ahead(["http://ratee.nulle-part.test/flux"], Reach::House);
        std::thread::sleep(second / 2);
        let started = Instant::now();
        let mut budget = Budget::new(Some(message), 5 * second);
        let resolved = resolve("ratee.nulle-part.test", 80, &mut budget, &|| false);
        assert!(resolved.is_err_and(|error| error.is::<Unresolved>()));
        assert!(waited(started, Duration::ZERO, 2 * second));
    }

    /// A redirection does not give its name a new time: the names of one
    /// opening resolve within the same limit.
    #[test]
    fn redirection_dans_le_meme_delai() -> Result<()> {
        let (port, _) = serve(answers)?;
        let within = SLOW + Duration::from_secs(1);
        let location = format!("http://premier.lent.test:{port}/vers/second.lent.test");
        let started = Instant::now();
        let opened = open(&location, Reach::House, within, None, &[], &|| false)?;
        assert!(matches!(opened, Opened::Ended(Some(UNRESOLVED))));
        assert!(waited(started, within, within + Duration::from_secs(2)));
        Ok(())
    }

    /// The user and password of an address reach the server, never the
    /// command line of curl.
    #[test]
    fn identifiants_hors_de_la_ligne_de_commande() -> Result<()> {
        let (port, requests) = serve(answers)?;
        let location = format!("http://user:p%40ss@radio.internet.test:{port}/son");
        assert_eq!(body(&location)?, b"son!");
        let sent = super::super::lock(&requests).join("");
        // Base64 of `user:p@ss`.
        assert!(sent.contains("Authorization: Basic dXNlcjpwQHNz"), "{sent}");
        let url = Url::parse(&location)?;
        let pinned = pin(&url, false, &mut ample(), &|| false)?;
        let command = command(&pinned, &[&"--max-time", &86400]);
        let arguments: Vec<_> = command.get_args().collect();
        assert!(
            !arguments
                .iter()
                .any(|argument| argument.to_string_lossy().contains("p%40ss")),
            "{arguments:?}"
        );
        assert!(config(&url).contains("p%40ss"));
        Ok(())
    }

    /// The URL in the configuration of curl: between quotes, escaped.
    #[test]
    fn configuration() -> Result<()> {
        let url = Url::parse(r#"http://radio.example.org/a?b="c"\d"#)?;
        assert_eq!(
            config(&url),
            "url = \"http://radio.example.org/a?b=%22c%22\\\\d\"\n"
        );
        Ok(())
    }

    /// The local network for an address of the house only, and never the
    /// rabbit itself; every address of a name judged.
    #[test]
    fn regle() {
        let house = IpAddr::V4(HOUSE);
        let mapped = IpAddr::V6(HOUSE.to_ipv6_mapped());
        let public = IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1));
        let public_v6 = IpAddr::V6(Ipv6Addr::new(0x2a01, 0xcb00, 0, 0, 0, 0, 0, 1));
        let link = IpAddr::V4(Ipv4Addr::new(169, 254, 1, 1));
        assert!(checked(&[public, public_v6], false).is_ok());
        assert!(checked(&[public_v6, house], false).is_err());
        assert!(checked(&[house, public], false).is_err());
        assert!(checked(&[mapped], false).is_err());
        assert!(checked(&[house, mapped, public], true).is_ok());
        assert!(checked(&[link], true).is_err());
        assert!(checked(&[IpAddr::V6(Ipv6Addr::LOCALHOST)], true).is_err());
    }

    /// The pin: every address, IPv6 between brackets, for the name with
    /// and without a final dot and for any host, on the port; nothing for
    /// an address written as such.
    #[test]
    fn epingle() -> Result<()> {
        let resolve = |entry: &str| ["--resolve".to_owned(), entry.to_owned()];
        let expected: Vec<String> = [
            resolve("radio.internet.test:443:127.0.0.1"),
            resolve("radio.internet.test.:443:127.0.0.1"),
            resolve("*:443:127.0.0.1"),
        ]
        .concat();
        for location in [
            "https://radio.internet.test/flux",
            "https://radio.internet.test./flux",
        ] {
            assert_eq!(
                pin(&Url::parse(location)?, false, &mut ample(), &|| false)?,
                expected
            );
        }
        let url = Url::parse("http://[2a01:cb00::1]:8000/flux")?;
        assert!(pin(&url, false, &mut ample(), &|| false)?.is_empty());
        let url = Url::parse("http://radio.nulle-part.test/flux")?;
        assert!(
            pin(&url, false, &mut ample(), &|| false).is_err_and(|error| error.is::<Unresolved>())
        );
        Ok(())
    }

    #[test]
    fn tetes() -> Result<()> {
        assert_eq!(status(b"HTTP/2 302\r\n\r\n"), Some(302));
        assert_eq!(status(b"ICY 200 OK\r\n\r\n"), Some(200));
        assert_eq!(status(b"SSH-2.0\r\n\r\n"), None);
        assert_eq!(
            redirection(b"HTTP/1.1 301 Moved\r\nlocation:  /a \r\n\r\n")?.as_deref(),
            Some("/a")
        );
        // The first `Location` counts, even empty.
        assert_eq!(
            redirection(b"HTTP/1.1 302 Found\r\nLocation: /a\r\nLocation: /b\r\n\r\n")?.as_deref(),
            Some("/a")
        );
        assert!(redirection(b"HTTP/1.1 302 Found\r\nLocation:\r\nLocation: /b\r\n\r\n").is_err());
        assert_eq!(
            redirection(b"HTTP/1.1 200 OK\r\nLocation: /a\r\n\r\n")?,
            None
        );
        assert!(redirection(b"HTTP/1.1 302 Found\r\nLocation:\r\n\r\n").is_err());
        assert!(redirection(b"HTTP/1.1 303 See Other\r\n\r\n").is_err());
        Ok(())
    }

    /// The options of curl: no configuration file (first), http(s) only,
    /// no proxy, no globbing, the URL on the standard input; its
    /// environment emptied.
    #[test]
    fn options_de_curl() {
        assert_eq!(CURL_OPTIONS[0], "-q");
        for pair in [
            ["--proto", "=http,https"],
            ["--noproxy", "*"],
            ["--config", "-"],
        ] {
            assert!(CURL_OPTIONS.windows(2).any(|window| window == pair));
        }
        assert!(CURL_OPTIONS.contains(&"--globoff"));
        assert!(CURL_OPTIONS.contains(&"--include"));
        assert!(!CURL_OPTIONS.iter().any(|option| option.contains('L')));
        let command = command(&[], &[]);
        let allowed = CURL_ENVIRONMENT.map(std::ffi::OsStr::new);
        let kept: Vec<_> = command.get_envs().map(|(name, _)| name).collect();
        assert!(kept.iter().all(|name| allowed.contains(name)), "{kept:?}");
    }
}
