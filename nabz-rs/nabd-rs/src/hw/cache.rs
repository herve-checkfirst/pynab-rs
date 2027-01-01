//! The cache of the sounds to keep (PROTOCOL.md, slot `"cache"` of a
//! sequence item): the chapters of the audio books, read at archive.org.
//!
//! A sound kept is downloaded by curl into a file of [`CACHE_DIR`] while
//! the decoder reads that file as it grows: the sound starts at once, as a
//! stream, but the download runs ahead of it, so that a cut of the Wi-Fi
//! goes unheard while the file is ahead. Cut, the download starts again
//! where it stopped (`curl -C <bytes>`), a few times. Once complete, the
//! file is read as any file (the decoder can seek in it), and the sound to
//! preload (slot `"preload"`, the next chapter) is downloaded in its turn.
//!
//! curl runs as nobody, at addresses checked ([`super::fetch`]), and writes
//! on its standard output; nabd-rs writes the file: neither curl nor the
//! decoder can write in the cache. The cache holds the sound playing and the
//! one to preload, nothing else: every other file goes when a sound kept
//! starts. Together at most [`MAX_BYTES`], and [`MIN_FREE_BYTES`] always
//! left free on the SD card (the rule of the podcasts). Without room, or a
//! download refused before its first byte (a chapter too long for the
//! cache), the sound is read as a stream, as without a cache.
//!
//! Names: `<key>.part` while downloading, `<key>` once complete, `<key>`
//! the start of the SHA-256 of the address. A `.part` found after a restart
//! of nabd-rs is resumed from its length.

use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError, Weak};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use sha2::{Digest, Sha256};

use super::fetch::{self, Answer, Opened, Reach};
use super::{Feeder, lock};

/// The cache of the rabbit: under /var, writable by nabd-rs
/// (`ProtectSystem=full`), out of the backups of nabzctl.
pub const CACHE_DIR: &str = "/var/cache/nabz/livres";
/// The sound playing and the one preloaded, together, at most: a chapter
/// of LibriVox takes about 0.5 MB a minute (64 kbit/s), 15 MB for 30
/// minutes.
pub const MAX_BYTES: u64 = 50 << 20;
/// Free space always left on the SD card (the rule of the podcasts: what
/// the system needs).
pub const MIN_FREE_BYTES: u64 = 100 << 20;
/// Less room than this: no download, the sound is read as a stream.
const MIN_ROOM: u64 = 1 << 20;
/// Tries of a download in a row without a byte received (the Wi-Fi gone),
/// [`RETRY_WAIT`] apart; a try cut after some bytes is followed by another
/// at once, and counts from 1 again.
const TRIES: u32 = 6;
#[cfg(not(test))]
const RETRY_WAIT: Duration = Duration::from_secs(10);
#[cfg(test)]
const RETRY_WAIT: Duration = Duration::from_millis(100);
/// curl gives up on a transfer stalled this long (the Wi-Fi gone without a
/// word): a try that failed.
const STALLED: u32 = 30;
/// The waits of the reader of a file still downloading: it looks again at
/// least this often (a stop, a new byte).
const READ_WAIT: Duration = Duration::from_millis(200);
/// Exit codes of curl worth another try: the network (resolve, connect,
/// partial file, timeout, TLS, empty reply, send, receive).
const RETRIED: [i32; 8] = [6, 7, 18, 28, 35, 52, 55, 56];

/// Where a sound kept is read ([`Cache::source`]).
pub enum Source {
    /// Complete in the cache.
    File(PathBuf),
    /// Being downloaded: read with [`feed`] as it grows.
    Growing(Arc<Download>),
}

/// Where a download is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    /// No byte received yet: the bytes of a `.part` left by an earlier
    /// download are not read before the server agrees to resume it.
    Waiting,
    /// Bytes in the file so far.
    Running(u64),
    /// Complete: the file has its final name.
    Done,
    /// Given up: the network, the server, or too large for the room.
    Failed,
}

/// A sound being downloaded into the cache.
pub struct Download {
    url: String,
    /// What the download may reach (that of the sound playing for its
    /// preload).
    reach: Reach,
    part: PathBuf,
    complete: PathBuf,
    /// Bytes the file may take, at most.
    limit: u64,
    state: Mutex<State>,
    changed: Condvar,
    stop: AtomicBool,
    curl: Mutex<Option<Feeder>>,
}

impl Download {
    fn state(&self) -> State {
        *lock(&self.state)
    }

    fn set(&self, state: State) {
        *lock(&self.state) = state;
        self.changed.notify_all();
    }

    /// Waits until the file holds more than `bytes`, the download ends, or
    /// [`READ_WAIT`]; the state then.
    fn wait_beyond(&self, bytes: u64) -> State {
        let guard = lock(&self.state);
        let (guard, _) = self
            .changed
            .wait_timeout_while(guard, READ_WAIT, |state| {
                matches!(*state, State::Waiting) || *state == State::Running(bytes)
            })
            .unwrap_or_else(PoisonError::into_inner);
        *guard
    }

    /// Waits for the first byte received (or the end): false if the
    /// download failed before it, or `stopped`.
    pub fn started(&self, stopped: &dyn Fn() -> bool) -> bool {
        loop {
            if stopped() {
                return false;
            }
            match self.wait_beyond(0) {
                State::Waiting => {}
                State::Running(_) | State::Done => return true,
                State::Failed => return false,
            }
        }
    }

    /// Waits `duration`, or less if the download is stopped.
    fn pause(&self, duration: Duration) {
        let guard = lock(&self.state);
        let _ = self
            .changed
            .wait_timeout_while(guard, duration, |_| !self.stopped());
    }

    /// Stops the download (curl killed); its file stays for the cleaning.
    fn cancel(&self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(curl) = lock(&self.curl).as_mut() {
            let _ = curl.0.kill();
        }
        self.changed.notify_all();
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    /// Downloads to the end, a few tries; then, the preload.
    fn run(&self, cache: &Weak<Cache>, preload: Option<String>) {
        let state = match self.download() {
            Ok(()) => State::Done,
            Err(error) => {
                if !self.stopped() {
                    tracing::warn!(error = format!("{error:#}"), url = self.url, "cache");
                }
                State::Failed
            }
        };
        self.set(state);
        if state == State::Done
            && let (Some(cache), Some(preload)) = (cache.upgrade(), preload)
        {
            cache.preload(&preload, self.reach);
        }
    }

    fn download(&self) -> Result<()> {
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.part)
            .with_context(|| format!("opening {}", self.part.display()))?;
        let mut failures = 0;
        let mut restarted = false;
        loop {
            let offset = file.metadata()?.len();
            let (received, status) = self.try_once(&mut file, offset)?;
            if self.stopped() {
                bail!("stopped");
            }
            // Nothing received from an offset is no proof of a complete
            // file (some servers answer a range past the end so).
            if status == Some(0) && (received > 0 || offset == 0) {
                file.sync_all()?;
                std::fs::rename(&self.part, &self.complete)?;
                return Ok(());
            }
            failures = if received > 0 { 1 } else { failures + 1 };
            let retried = status.is_some_and(|code| RETRIED.contains(&code));
            if !retried && received == 0 && offset > 0 && !restarted {
                // The server does not resume there (the file changed, no
                // ranges): once from the start.
                file.set_len(0)?;
                restarted = true;
                continue;
            }
            if !retried || failures >= TRIES {
                bail!("curl: exit {status:?} after {} bytes", offset + received);
            }
            if received == 0 {
                self.pause(RETRY_WAIT);
            }
        }
    }

    /// One try of curl from `offset`: the bytes received, and its exit code
    /// (None: killed, or the file full).
    fn try_once(&self, file: &mut File, offset: u64) -> Result<(u64, Option<i32>)> {
        let room = self.limit.saturating_sub(offset);
        let mut options: Vec<&dyn std::fmt::Display> = vec![
            &"--connect-timeout",
            &15,
            &"--speed-limit",
            &1,
            &"--speed-time",
            &STALLED,
            &"--max-filesize",
            &room,
        ];
        if offset > 0 {
            options.extend([&"-C" as &dyn std::fmt::Display, &offset]);
        }
        let Answer {
            curl,
            body: mut output,
        } = match fetch::open(
            &self.url,
            self.reach,
            fetch::RESOLVE_TIMEOUT,
            None, // its own resolution, never one started by a message
            &options,
            &|| self.stopped(),
        )? {
            Opened::Answer(answer) => answer,
            Opened::Ended(code) => return Ok((0, code)),
        };
        *lock(&self.curl) = Some(curl);
        if self.stopped() {
            self.cancel();
        }
        let mut buffer = vec![0u8; 1 << 16];
        let mut received = 0u64;
        let copied = loop {
            let read = match output.read(&mut buffer) {
                Ok(0) => break Ok(()),
                Ok(read) => read,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => break Err(error),
            };
            if received + read as u64 > room {
                break Err(io::Error::other("larger than the room of the cache"));
            }
            if let Err(error) = file.write_all(&buffer[..read]) {
                break Err(error);
            }
            received += read as u64;
            self.set(State::Running(offset + received));
        };
        let mut curl = lock(&self.curl).take().context("curl gone")?;
        if copied.is_err() {
            let _ = curl.0.kill();
        }
        let status = curl.0.wait()?;
        copied.context("writing the cache")?;
        Ok((received, status.code()))
    }
}

/// Length of a file, 0 if absent.
fn file_length(path: &Path) -> u64 {
    std::fs::metadata(path).map_or(0, |metadata| metadata.len())
}

/// Free bytes of the file system of `path`.
fn free_bytes(path: &Path) -> u64 {
    rustix::fs::statvfs(path).map_or(0, |stats| stats.f_bavail.saturating_mul(stats.f_frsize))
}

/// The name of the file of a sound in the cache: the start of the SHA-256
/// of its address, in hexadecimal.
fn key(url: &str) -> String {
    Sha256::digest(url.as_bytes())[..16]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub struct Cache {
    dir: PathBuf,
    /// [`MAX_BYTES`] and [`MIN_FREE_BYTES`] (the tests change them).
    max_bytes: u64,
    min_free: u64,
    /// The downloads of the sound playing and of the one preloaded, by
    /// address.
    downloads: Mutex<HashMap<String, Arc<Download>>>,
    /// Itself, for the downloads that start the preload.
    this: Weak<Cache>,
}

impl Cache {
    pub fn new(dir: impl Into<PathBuf>) -> Arc<Cache> {
        Cache::with_limits(dir, MAX_BYTES, MIN_FREE_BYTES)
    }

    fn with_limits(dir: impl Into<PathBuf>, max_bytes: u64, min_free: u64) -> Arc<Cache> {
        let dir = dir.into();
        Arc::new_cyclic(|this| Cache {
            dir,
            max_bytes,
            min_free,
            downloads: Mutex::default(),
            this: this.clone(),
        })
    }

    fn complete(&self, url: &str) -> PathBuf {
        self.dir.join(key(url))
    }

    fn part(&self, url: &str) -> PathBuf {
        self.dir.join(format!("{}.part", key(url)))
    }

    /// Where to read `url`, which starts now, `preload` to download once it
    /// is complete, both for `reach` (`url` checked for it before: a file
    /// kept is read without a check); None: read it as a stream (no room,
    /// no cache folder). Everything else leaves the cache.
    pub fn source(&self, url: &str, preload: Option<&str>, reach: Reach) -> Option<Source> {
        if let Err(error) = std::fs::create_dir_all(&self.dir) {
            tracing::warn!(%error, dir = %self.dir.display(), "cache");
            return None;
        }
        let kept: Vec<&str> = std::iter::once(url).chain(preload).collect();
        let mut downloads = lock(&self.downloads);
        downloads.retain(|address, download| {
            let keep = kept.contains(&address.as_str());
            if !keep {
                download.cancel();
            }
            keep
        });
        self.clean(&kept);
        let complete = self.complete(url);
        if complete.is_file() {
            drop(downloads);
            if let Some(preload) = preload {
                self.preload(preload, reach);
            }
            return Some(Source::File(complete));
        }
        if let Some(download) = downloads.get(url)
            && download.state() != State::Failed
        {
            return Some(Source::Growing(Arc::clone(download)));
        }
        let download = self.start(&mut downloads, url, preload, reach)?;
        Some(Source::Growing(download))
    }

    /// Downloads `url` after the sound playing, if not there yet and if
    /// there is room.
    fn preload(&self, url: &str, reach: Reach) {
        let mut downloads = lock(&self.downloads);
        if !self.complete(url).is_file() && !downloads.contains_key(url) {
            self.start(&mut downloads, url, None, reach);
        }
    }

    /// Starts the download of `url` beside the other files of the cache;
    /// None without room.
    fn start(
        &self,
        downloads: &mut HashMap<String, Arc<Download>>,
        url: &str,
        preload: Option<&str>,
        reach: Reach,
    ) -> Option<Arc<Download>> {
        let part = self.part(url);
        let others: u64 = self
            .files()
            .filter(|path| *path != part)
            .map(|path| file_length(&path))
            .sum();
        let room = self
            .max_bytes
            .saturating_sub(others)
            .min((free_bytes(&self.dir) + file_length(&part)).saturating_sub(self.min_free));
        if room < MIN_ROOM {
            tracing::info!(room, url, "cache: no room, read as a stream");
            return None;
        }
        let download = Arc::new(Download {
            url: url.to_owned(),
            reach,
            part,
            complete: self.complete(url),
            limit: room,
            state: Mutex::new(State::Waiting),
            changed: Condvar::new(),
            stop: AtomicBool::new(false),
            curl: Mutex::new(None),
        });
        let running = Arc::clone(&download);
        let cache = self.this.clone();
        let preload = preload.map(str::to_owned);
        let spawned = std::thread::Builder::new()
            .name("cache".to_owned())
            .spawn(move || running.run(&cache, preload));
        if let Err(error) = spawned {
            tracing::warn!(%error, "cache: thread");
            return None;
        }
        downloads.insert(url.to_owned(), Arc::clone(&download));
        Some(download)
    }

    /// The files of the cache.
    fn files(&self) -> impl Iterator<Item = PathBuf> {
        std::fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
    }

    /// Removes every file but those of `kept`.
    fn clean(&self, kept: &[&str]) {
        let names: Vec<PathBuf> = kept
            .iter()
            .flat_map(|url| [self.complete(url), self.part(url)])
            .collect();
        for path in self.files() {
            if !names.contains(&path) {
                let _ = std::fs::remove_file(&path);
            }
        }
    }
}

/// Copies a sound being downloaded to `output` (the decoder's pipe) as it
/// grows, until its end; an error if the download failed (the sound is cut
/// short: not played to its end). The decoder gone (a broken pipe) or
/// `stopped`: the end.
pub fn feed(
    download: &Download,
    output: &mut impl Write,
    stopped: &dyn Fn() -> bool,
) -> Result<()> {
    if !download.started(stopped) {
        if stopped() {
            return Ok(());
        }
        bail!("download of {} failed", download.url);
    }
    let mut file = match File::open(&download.part) {
        Ok(file) => file,
        // Completed meanwhile.
        Err(error) if error.kind() == io::ErrorKind::NotFound => File::open(&download.complete)?,
        Err(error) => return Err(error).context("opening the cache"),
    };
    let mut buffer = vec![0u8; 1 << 16];
    let mut position = 0u64;
    loop {
        if stopped() {
            return Ok(());
        }
        // Read before the file: Done seen, the file is all there.
        let state = download.state();
        let read = match file.read(&mut buffer) {
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error).context("reading the cache"),
        };
        if read > 0 {
            match output.write_all(&buffer[..read]) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::BrokenPipe => return Ok(()),
                Err(error) => return Err(error).context("feeding the decoder"),
            }
            position += read as u64;
            continue;
        }
        match state {
            State::Done => return Ok(()),
            State::Failed => bail!("download of {} failed", download.url),
            State::Waiting | State::Running(_) => {
                if download.stopped() {
                    bail!("download of {} stopped", download.url);
                }
                download.wait_beyond(position);
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::{TcpListener, TcpStream};

    /// A server of one file over HTTP/1.0, which honours `Range:
    /// bytes=N-` and, while `cut` holds bytes, closes the connection after
    /// that many (the Wi-Fi lost); `requests` counts what it served.
    pub(crate) struct Server {
        pub(crate) address: String,
        requests: Arc<Mutex<Vec<u64>>>,
    }

    pub(crate) fn serve(body: Vec<u8>, cuts: Vec<usize>) -> Result<Server> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let address = format!("http://{}/chapitre.mp3", listener.local_addr()?);
        let requests = Arc::new(Mutex::new(Vec::new()));
        let served = Arc::clone(&requests);
        let cuts = Arc::new(Mutex::new(cuts));
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let _ = answer(stream, &body, &served, &cuts);
            }
        });
        Ok(Server { address, requests })
    }

    fn answer(
        mut stream: TcpStream,
        body: &[u8],
        served: &Mutex<Vec<u64>>,
        cuts: &Mutex<Vec<usize>>,
    ) -> io::Result<()> {
        let mut from = 0usize;
        let mut reader = BufReader::new(stream.try_clone()?);
        loop {
            let mut line = String::new();
            reader.read_line(&mut line)?;
            if line.trim().is_empty() {
                break;
            }
            if let Some(range) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
                from = range.trim().trim_end_matches('-').parse().unwrap_or(0);
            }
        }
        lock(served).push(from as u64);
        if from > body.len() {
            return stream.write_all(b"HTTP/1.0 416 Range Not Satisfiable\r\n\r\n");
        }
        let rest = &body[from..];
        let (status, extra) = if from > 0 {
            (
                "206 Partial Content",
                format!(
                    "Content-Range: bytes {from}-{}/{}\r\n",
                    body.len() - 1,
                    body.len()
                ),
            )
        } else {
            ("200 OK", String::new())
        };
        write!(
            stream,
            "HTTP/1.0 {status}\r\nContent-Length: {}\r\n{extra}\r\n",
            rest.len()
        )?;
        let cut = lock(cuts).pop();
        match cut {
            Some(cut) => stream.write_all(&rest[..cut.min(rest.len())]),
            None => stream.write_all(rest),
        }
    }

    fn body(length: usize) -> Vec<u8> {
        (0..length).map(|index| (index % 251) as u8).collect()
    }

    /// Everything [`feed`] gives of `source`.
    fn read_all(source: Source) -> Result<Vec<u8>> {
        match source {
            Source::File(path) => Ok(std::fs::read(path)?),
            Source::Growing(download) => {
                let mut output = Vec::new();
                feed(&download, &mut output, &|| false)?;
                Ok(output)
            }
        }
    }

    /// A cache of `folder` that holds 2 MB, whatever the free space.
    pub(crate) fn cache(folder: &Path) -> Arc<Cache> {
        Cache::with_limits(folder, HOLDS, 0)
    }

    const HOLDS: u64 = 2 << 20;

    /// Read while it downloads, then from the file: the same bytes; once
    /// complete, the preload comes in its turn, and the file is read as a
    /// file.
    #[test]
    fn telecharge_puis_garde() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let first = serve(body(300_000), Vec::new())?;
        let second = serve(body(1000), Vec::new())?;
        let cache = cache(folder.path());
        let source = cache
            .source(&first.address, Some(&second.address), Reach::House)
            .context("no source")?;
        assert!(matches!(source, Source::Growing(_)));
        assert_eq!(read_all(source)?, body(300_000));
        // The preload, after the first.
        for _ in 0..100 {
            if cache.complete(&second.address).is_file() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let source = cache
            .source(&second.address, None, Reach::House)
            .context("no source")?;
        assert!(matches!(source, Source::File(_)));
        assert_eq!(read_all(source)?, body(1000));
        // The first left the cache with the next sound.
        assert!(!cache.complete(&first.address).exists());
        assert_eq!(lock(&first.requests).len(), 1);
        Ok(())
    }

    /// The Wi-Fi lost twice in the middle: resumed where it stopped, the
    /// whole file read once.
    #[test]
    fn coupure_reprise() -> Result<()> {
        let folder = tempfile::tempdir()?;
        // Popped from the end: the first request cut at 100 000 bytes, the
        // second 50 000 bytes later.
        let server = serve(body(300_000), vec![50_000, 100_000])?;
        let cache = cache(folder.path());
        let source = cache
            .source(&server.address, None, Reach::House)
            .context("no source")?;
        assert_eq!(read_all(source)?, body(300_000));
        assert_eq!(*lock(&server.requests), [0, 100_000, 150_000]);
        Ok(())
    }

    /// A file left cut short (nabd-rs stopped while it downloaded):
    /// resumed from its length; one whose server no longer has those bytes
    /// (the file changed): from the start.
    #[test]
    fn fichier_tronque_repris() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let server = serve(body(200_000), Vec::new())?;
        let cache = cache(folder.path());
        std::fs::write(cache.part(&server.address), &body(200_000)[..80_000])?;
        let source = cache
            .source(&server.address, None, Reach::House)
            .context("no source")?;
        assert_eq!(read_all(source)?, body(200_000));
        assert_eq!(*lock(&server.requests), [80_000]);
        let longer = serve(body(1000), Vec::new())?;
        std::fs::write(cache.part(&longer.address), body(5000))?;
        let source = cache
            .source(&longer.address, None, Reach::House)
            .context("no source")?;
        // Not the 5000 bytes left there: the file of the server.
        assert_eq!(read_all(source)?, body(1000));
        assert_eq!(*lock(&longer.requests), [5000, 0]);
        Ok(())
    }

    /// No room (free space, or a chapter larger than the cache): read as a
    /// stream; a server that fails: the feed fails, never a sound cut
    /// short said played.
    #[test]
    fn cache_plein_et_echec() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let server = serve(body(1000), Vec::new())?;
        let full = Cache::with_limits(folder.path(), MAX_BYTES, u64::MAX);
        assert!(full.source(&server.address, None, Reach::House).is_none());
        // Larger than its room: curl refuses it before its first byte.
        let large = serve(body(HOLDS as usize + 1), Vec::new())?;
        let cache = cache(folder.path());
        let Some(Source::Growing(download)) = cache.source(&large.address, None, Reach::House)
        else {
            bail!("not a download");
        };
        assert!(!download.started(&|| false));
        // Nothing listens there: the tries, then a failure (tested with
        // one try: TRIES x RETRY_WAIT is a minute).
        let gone = "http://127.0.0.1:9/chapitre.mp3";
        let Some(Source::Growing(download)) = cache.source(gone, None, Reach::House) else {
            bail!("not a download");
        };
        download.cancel();
        let mut output = Vec::new();
        assert!(feed(&download, &mut output, &|| false).is_err());
        Ok(())
    }

    #[test]
    fn noms() {
        assert_eq!(key("https://archive.example/1.mp3").len(), 32);
        assert_ne!(
            key("https://archive.example/1.mp3"),
            key("https://archive.example/2.mp3")
        );
    }
}
