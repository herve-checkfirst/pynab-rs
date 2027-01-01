//! Sound: mp3, wav, AAC-LC (m4a or ADTS, of MPEG-4 or MPEG-2; HE-AAC by
//! its AAC-LC core), Ogg Vorbis, Opus or FLAC files, or radio streams (http),
//! played by aplay on the rabbit's sound card (pynab:
//! nabd/sound_alsa.py). One sound at a time: starting a sound stops the
//! current one.
//!
//! The decoding (symphonia, pure Rust; Opus by symphonia-opus) runs in a
//! child process, nabd-rs itself (`nabd-rs decode`, hidden), without root,
//! without new privileges and with its address space limited: a panic of a
//! decoder, or a forged file asking for a huge allocation, ends that sound,
//! never the daemon.
//! The child reads the sound on its standard input (the file, opened by
//! nabd-rs, or the output of curl for a stream) and writes chunks of PCM on
//! its standard output: a header (rate, channels, length in bytes: u32
//! little-endian) then the S16_LE samples. nabd-rs starts aplay at the
//! format of the first chunk, and again when the format changes (the
//! chained Ogg streams of the radios: new headers at each song). Between
//! the two, the bass and treble of the rabbit ([`crate::tone`]): the one
//! place where every sound passes.
//!
//! A sound may start further in (slot `"start"` of a sequence item): the
//! decoder skips there before it plays, reading the frames without decoding
//! them (symphonia's accurate seek), from a file or a stream alike. The
//! time played (the PCM aplay took, not what still waits in its pipe) is
//! counted: a command stopped says where (PROTOCOL.md, `"position"`). The
//! sounds to keep (slot `"cache"`) are read through [`super::cache`].
//!
//! The music of a phone (the Bluetooth speaker, 1.15): a resource
//! `bluetooth:RATE:CHANNELS:PCM` ([`Phone`]), where BlueALSA gives the PCM
//! already decoded. `bluealsa-cli open PCM`, as nobody, writes it raw
//! (S16_LE) on its output, the decoder (`nabd-rs decode --raw RATE
//! CHANNELS`) cuts it into chunks without symphonia; the rest is that of a
//! radio. After [`PHONE_SILENCE`] without a byte (a phone paused, gone), the
//! decoder ends: the queue of nabd-rs never stays blocked.
//!
//! On the simulated hardware, the real decoder, and instead of aplay a sink
//! (`nabd-rs sink`, hidden) that reads the PCM at the pace of the sound and
//! throws it away: commands last as long as their sounds.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::fd::AsFd;
use std::os::unix::process::CommandExt;
use std::process::{Child, ChildStdin, ChildStdout, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use nabclient::phone::{self, Phone};
use symphonia::core::audio::GenericAudioBufferRef;
use symphonia::core::codecs::audio::well_known::{CODEC_ID_AAC, CODEC_ID_OPUS};
use symphonia::core::codecs::audio::{AudioCodecParameters, AudioDecoder, AudioDecoderOptions};
use symphonia::core::errors::{Error as SymphoniaError, SeekErrorKind};
use symphonia::core::formats::{FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::{MediaSource, ReadOnlySource};
use symphonia::core::units::{Time, Timestamp};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

pub use nabclient::Position;

use super::cache::{self, Cache, Source};
use super::fetch::{self, Ahead, Opened, Reach};
use super::{Feeder, lock};
use crate::tone::{Filter, ToneSetting};

/// The sound card of the TagTagTag (wm8960); aplay converts rate and
/// channels.
pub const DEVICE: &str = "plughw:CARD=tagtagtagsound";

/// User and group of the decoder and of curl when nabd-rs runs as root:
/// nobody and nogroup (Debian). The decoder reads only its standard input,
/// curl only the network.
const NOBODY: u32 = 65534;

/// Address space of the decoder: a forged file fails an allocation in the
/// decoder, which aborts, before the memory of the rabbit runs out. A limit
/// of the process (RLIMIT_AS), not of the unit: the firmware of the
/// Raspberry Pi turns the memory controller of the cgroups off
/// (`cgroup_disable=memory`), so a `MemoryMax=` would do nothing. A static
/// binary of ~3 MB, the index of a long podcast (a few MB) and the buffers
/// of a packet fit easily.
const DECODER_ADDRESS_SPACE: u64 = 48 << 20;

/// Consecutive packets that do not decode before the decoder gives up.
const MAX_DECODE_FAILURES: u32 = 100;

/// Largest chunk of PCM accepted from the decoder (a FLAC block of 65535
/// frames in 8 channels is just under).
const MAX_CHUNK: usize = 1 << 20;
const MAX_RATE: u32 = 384_000;
const MAX_CHANNELS: u32 = 8;
/// Header of a chunk: rate, channels, length.
const HEADER: usize = 12;

/// What [`sink`] reads at a time (93 ms of 22 kHz mono): like aplay, it
/// takes from its pipe only a little ahead of the sound played.
const SINK_PIECE: usize = 4096;

/// The longest connection to the server of a stream (the secure one
/// included), in seconds: then curl gives up (code 28).
const STREAM_CONNECT_S: u64 = 3;
/// The longest resolution of the names of a stream, its redirections
/// included, from the start of its message (`fetch::resolve_ahead`: while
/// the ears move and the jingle plays, 3.5 s at most), else from the start
/// of its own: then, not resolved (code 6).
/// Long enough for a name that the system resolves only at its second try
/// (5 s later, as measured on a rabbit); a name not found is told by 7 s,
/// in time for the wait of the Listen button of the Radios page (8 s,
/// nabweb-rs). A server that does not answer ([`STREAM_CONNECT_S`]) is
/// told in time after a quick resolution (by 3.5 + 3 = 6.5 s), not always
/// after a slow one (5 + 3 = 8 s): the page then says its neutral words.
/// Shorter than the `fetch::RESOLVE_TIMEOUT` of a sound kept in the cache,
/// tried again later.
const STREAM_RESOLVE: Duration = Duration::from_secs(7);

/// The decoder of a phone ends after this long without a byte.
pub const PHONE_SILENCE: Duration = Duration::from_secs(10);
/// What the decoder of a phone reads at a time, at most: 4096 frames of
/// stereo (93 ms at 44.1 kHz), the delay it adds.
const RAW_PIECE: usize = 4096 * 2 * 2;

/// Interval of the checks of a child's end, while `stop` may kill it.
const WAIT_STEP: Duration = Duration::from_millis(10);

/// How a sound ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Played,
    /// Stopped by `stop`, a new sound or a cancellation.
    Stopped,
    /// Not found, not decodable, or aplay failed.
    Failed,
}

/// Command lines of the decoder, of the player, its device included, and
/// of the reader of a phone's PCM (the tests use fakes).
struct Programs {
    decoder: Vec<String>,
    player: Vec<String>,
    /// `bluealsa-cli`: `open PCM` is added.
    phone: Vec<String>,
    /// Log each sound, since the sink plays it without a sound.
    simulated: bool,
}

/// The running binary, even replaced on disk by an update.
const SELF: &str = "/proc/self/exe";

fn command_line(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

impl Default for Programs {
    fn default() -> Programs {
        Programs {
            decoder: command_line(&[SELF]),
            player: command_line(&["aplay", "-q", "-D", DEVICE]),
            phone: command_line(&["bluealsa-cli"]),
            simulated: false,
        }
    }
}

impl Programs {
    /// The real decoder, and the sink instead of aplay.
    #[cfg(test)]
    fn simulated() -> Programs {
        Programs::simulated_at(SELF)
    }

    /// The same, with nabd-rs at `exe`.
    fn simulated_at(exe: &str) -> Programs {
        Programs {
            decoder: command_line(&[exe]),
            player: command_line(&[exe, "sink"]),
            phone: command_line(&["bluealsa-cli"]),
            simulated: true,
        }
    }
}

struct Playback {
    stop: AtomicBool,
    decoder: Mutex<Option<Child>>,
    aplay: Mutex<Option<Child>>,
    done: watch::Receiver<Option<Outcome>>,
    /// Nanoseconds of sound taken by aplay ([`pump`]).
    played: AtomicU64,
    /// The exit code of curl, if it ended before any answer of the stream.
    curl: OnceLock<i32>,
}

impl Playback {
    fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
        for slot in [&self.decoder, &self.aplay] {
            if let Some(child) = lock(slot).as_mut() {
                let _ = child.kill();
            }
        }
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    /// The sound taken by aplay so far.
    fn played(&self) -> Duration {
        Duration::from_nanos(self.played.load(Ordering::SeqCst))
    }
}

#[derive(Clone, Default)]
pub struct Sound {
    current: Arc<Mutex<Option<Arc<Playback>>>>,
    programs: Arc<Programs>,
    tone: ToneSetting,
    /// The sounds to keep (None: read as streams).
    cache: Option<Arc<Cache>>,
}

/// How to play the sounds of a sequence item (PROTOCOL.md).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Options {
    /// Where the first sound starts (slot `"start"`).
    pub start: Duration,
    /// Its sounds read at an address are kept in the cache (slot
    /// `"cache"`), and this one downloaded after them (slot `"preload"`).
    pub cache: bool,
    pub preload: Option<String>,
    /// What its sounds read at an address may reach: the house for the
    /// owner, the Internet only for a third-party service (the default).
    pub reach: Reach,
    /// The resolutions started ahead by its message, if any
    /// (`fetch::resolve_ahead`): the name of a stream may be known already.
    pub ahead: Option<Ahead>,
}

impl Options {
    /// The options of the sounds of the owner, played from their start.
    fn of_the_owner() -> Options {
        Options {
            reach: Reach::House,
            ..Options::default()
        }
    }
}

/// How a list of sounds ended: whether each one could be played (a stopped
/// sound is no failure), and where it was then (the rank of the sound in
/// the list).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Listened {
    pub played: bool,
    pub position: Position,
    /// The exit code of curl for a stream that failed before any answer
    /// ([`fetch::CurlEnded`]).
    pub curl: Option<i32>,
}

/// What a log may say of `location`: the music of a phone as its prefix
/// alone (the path of its PCM holds the address of the phone).
fn loggable(location: &str) -> &str {
    if location.starts_with(phone::PREFIX) {
        phone::PREFIX
    } else {
        location
    }
}

/// Length of the ID3v2 tag at the start of a file (0: none). Symphonia 0.5
/// fails on some of them (empty tags of the nabradio jingles): skipped.
pub fn id3v2_length(header: &[u8; 10]) -> u64 {
    if &header[..3] != b"ID3" {
        return 0;
    }
    let size = header[6..10]
        .iter()
        .fold(0u64, |size, byte| (size << 7) | u64::from(byte & 0x7F));
    let footer = if header[5] & 0x10 != 0 { 10 } else { 0 };
    10 + size + footer
}

fn is_stream(location: &str) -> bool {
    location.starts_with("http://") || location.starts_with("https://")
}

/// Extension of a location, a hint for the decoder: 1 to 4 letters or
/// digits.
fn extension(location: &str) -> Option<&str> {
    let (_, extension) = location.rsplit_once('.')?;
    let valid = (1..=4).contains(&extension.len())
        && extension.bytes().all(|byte| byte.is_ascii_alphanumeric());
    valid.then_some(extension)
}

/// Runs a child as nobody when nabd-rs runs as root (std also empties its
/// supplementary groups).
pub(super) fn unprivileged(command: &mut Command) -> &mut Command {
    if rustix::process::geteuid().is_root() {
        command.uid(NOBODY).gid(NOBODY);
    }
    command
}

/// Waits for the child of `slot` (None: no child, or not waitable), left in
/// the slot meanwhile for `stop` to kill it.
fn wait_child(slot: &Mutex<Option<Child>>) -> Option<ExitStatus> {
    loop {
        {
            let mut guard = lock(slot);
            let child = guard.as_mut()?;
            match child.try_wait() {
                Ok(None) => {}
                Ok(Some(status)) => {
                    *guard = None;
                    return Some(status);
                }
                Err(_) => {
                    *guard = None;
                    return None;
                }
            }
        }
        std::thread::sleep(WAIT_STEP);
    }
}

fn kill_child(slot: &Mutex<Option<Child>>) {
    if let Some(child) = lock(slot).as_mut() {
        let _ = child.kill();
    }
}

/// Format of a chunk of PCM.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Format {
    rate: u32,
    channels: u32,
}

/// Writes samples as chunks (at most MAX_CHUNK bytes each); `bytes` is
/// reused from one call to the next.
fn write_chunks(
    output: &mut impl Write,
    format: Format,
    samples: &[i16],
    bytes: &mut Vec<u8>,
) -> io::Result<()> {
    let channels = format.channels as usize;
    let per_chunk = MAX_CHUNK / 2 / channels * channels;
    for part in samples.chunks(per_chunk) {
        bytes.clear();
        bytes.extend(format.rate.to_le_bytes());
        bytes.extend(format.channels.to_le_bytes());
        // At most MAX_CHUNK.
        bytes.extend((part.len() as u32 * 2).to_le_bytes());
        bytes.extend(part.iter().flat_map(|sample| sample.to_le_bytes()));
        output.write_all(bytes)?;
    }
    Ok(())
}

/// Reads a chunk of the decoder into `bytes`: its format, None at the end.
/// The decoder is not trusted: its header is checked.
fn read_chunk(input: &mut impl Read, bytes: &mut Vec<u8>) -> Result<Option<Format>> {
    let mut header = [0u8; HEADER];
    match input.read_exact(&mut header) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(error) => return Err(error).context("reading the decoder"),
    }
    let field = |index: usize| {
        u32::from_le_bytes([
            header[index],
            header[index + 1],
            header[index + 2],
            header[index + 3],
        ])
    };
    let format = Format {
        rate: field(0),
        channels: field(4),
    };
    let length = field(8) as usize;
    ensure!(
        (1..=MAX_RATE).contains(&format.rate)
            && (1..=MAX_CHANNELS).contains(&format.channels)
            && length <= MAX_CHUNK
            && length.is_multiple_of(2 * format.channels as usize),
        "invalid chunk from the decoder: {format:?}, {length} bytes"
    );
    bytes.resize(length, 0);
    input
        .read_exact(bytes)
        .context("reading the decoder (chunk)")?;
    Ok(Some(format))
}

/// What feeds the decoder besides a file: curl for a stream (bluealsa-cli
/// for a phone), or the reader of a sound being downloaded into the cache.
enum Feed {
    Nothing,
    Stream(Feeder),
    Cache(std::thread::JoinHandle<Result<()>>),
}

impl Feed {
    /// Its end, once the decoder ended: curl stopped, or the failure of the
    /// download (a sound cut short).
    fn finish(self) -> Result<()> {
        match self {
            Feed::Nothing => Ok(()),
            Feed::Stream(curl) => {
                drop(curl);
                Ok(())
            }
            Feed::Cache(reader) => reader
                .join()
                .unwrap_or_else(|_| bail!("the reader of the cache panicked")),
        }
    }
}

/// The input of the decoder: the file, opened here (the decoder runs as
/// nobody), the output of curl for a stream, or a pipe from the cache for
/// a sound to keep (`cache`: the cache, and the sound to preload), an
/// address checked for `reach` first (a sound kept in the cache too), the
/// name of a stream perhaps resolved ahead by its message (`ahead`). A
/// sound of a third-party service is opened without any link, beneath its
/// folder ([`crate::resources::open_service_sound`]).
fn decoder_input(
    location: &str,
    reach: Reach,
    ahead: Option<Ahead>,
    cache: Option<(&Cache, Option<&str>)>,
    playback: &Arc<Playback>,
    programs: &Programs,
) -> Result<(Stdio, Feed)> {
    if let Some(phone) = Phone::parse(location) {
        let (program, arguments) = programs.phone.split_first().context("no reader of PCM")?;
        let mut reader = Command::new(program);
        reader.args(arguments).args(["open", &phone.pcm]);
        // Its errors may name the PCM (the address of the phone): not kept.
        let mut reader = unprivileged(reader.stdout(Stdio::piped()).stderr(Stdio::null()))
            .spawn()
            .context("bluealsa-cli")?;
        let output = reader.stdout.take().context("bluealsa-cli output")?;
        return Ok((Stdio::from(output), Feed::Stream(Feeder(reader))));
    }
    if !is_stream(location) {
        return Ok((Stdio::from(open_file(location)?), Feed::Nothing));
    }
    fetch::check(location, reach)?;
    match cache.and_then(|(cache, preload)| cache.source(location, preload, reach)) {
        Some(Source::File(path)) => return Ok((Stdio::from(open_file(&path)?), Feed::Nothing)),
        Some(Source::Growing(download)) if download.started(&|| playback.stopped()) => {
            let (reader, mut writer) = io::pipe()?;
            let playback = Arc::clone(playback);
            let feeder = std::thread::Builder::new()
                .name("cache reader".to_owned())
                .spawn(move || cache::feed(&download, &mut writer, &|| playback.stopped()))?;
            return Ok((Stdio::from(reader), Feed::Cache(feeder)));
        }
        // No room, or not even a byte: read as a stream.
        _ => {}
    }
    // A stream: curl reads it (for a day at most, at addresses checked:
    // super::fetch), the decoder decodes as it comes.
    let stopped = || playback.stopped();
    let options: [&dyn std::fmt::Display; 4] = [
        &"--connect-timeout",
        &STREAM_CONNECT_S,
        &"--max-time",
        &86400,
    ];
    match fetch::open(location, reach, STREAM_RESOLVE, ahead, &options, &stopped)? {
        Opened::Answer(answer) => Ok((Stdio::from(answer.body), Feed::Stream(answer.curl))),
        Opened::Ended(code) => Err(fetch::CurlEnded(code).into()),
    }
}

fn open_file(location: impl AsRef<std::path::Path>) -> Result<File> {
    let location = location.as_ref();
    let services = std::path::Path::new(crate::resources::SERVICES_STATE);
    let file = crate::resources::open_service_sound(services, location)
        .unwrap_or_else(|| File::open(location))
        .with_context(|| format!("opening {}", location.display()))?;
    ensure!(
        file.metadata()?.is_file(),
        "{}: not a file",
        location.display()
    );
    Ok(file)
}

/// Starts the decoder on `input`; its command is dropped on return, so
/// that only the decoder holds the input (curl's pipe).
fn spawn_decoder(
    programs: &Programs,
    location: &str,
    start: Duration,
    input: Stdio,
) -> Result<Child> {
    let (program, arguments) = programs.decoder.split_first().context("no decoder")?;
    let mut command = Command::new(program);
    command.arg0("nabd-rs").args(arguments).arg("decode");
    if let Some(phone) = Phone::parse(location) {
        command.args([
            "--raw",
            &phone.rate.to_string(),
            &phone.channels.to_string(),
        ]);
    } else if let Some(extension) = extension(location) {
        command.args(["--extension", extension]);
    }
    if !start.is_zero() {
        command.args(["--start", &start.as_secs_f64().to_string()]);
    }
    unprivileged(command.stdin(input).stdout(Stdio::piped()))
        .spawn()
        .context("decoder")
}

/// The player (aplay on its device, or the sink) at a format.
fn player_command(programs: &Programs, format: Format) -> Result<Command> {
    let (program, arguments) = programs.player.split_first().context("no player")?;
    let mut command = Command::new(program);
    if programs.simulated {
        command.arg0("nabd-rs");
    }
    command
        .args(arguments)
        .args(["-t", "raw", "-f", "S16_LE"])
        .args([
            "-r",
            &format.rate.to_string(),
            "-c",
            &format.channels.to_string(),
        ]);
    Ok(command)
}

fn spawn_player(programs: &Programs, format: Format) -> Result<Child> {
    player_command(programs, format)?
        .stdin(Stdio::piped())
        .spawn()
        .context("aplay")
}

/// Ends aplay: the end of its input, then its end (the sound plays to the
/// end, unless `stop` kills it).
fn finish_player(input: Option<ChildStdin>, playback: &Playback) -> Result<()> {
    drop(input);
    if playback.stopped() {
        kill_child(&playback.aplay);
    }
    match wait_child(&playback.aplay) {
        Some(status) if !status.success() && !playback.stopped() => bail!("aplay: {status}"),
        _ => Ok(()),
    }
}

/// Copies the chunks of the decoder to aplay, started (again) at the format
/// of the chunks, until the end of the decoder or `stop`; each chunk
/// through the bass and treble of the moment. After each chunk, the sound
/// aplay took: what was written, less what still waits in the pipe (its
/// default size, 64 KB: 0.4 s of 44.1 kHz stereo, 1.5 s of 22 kHz mono),
/// so that a command stopped says the time heard, to aplay's own buffer
/// (half a second at most) and one chunk.
fn pump(
    mut output: ChildStdout,
    playback: &Playback,
    programs: &Programs,
    tone: &ToneSetting,
) -> Result<()> {
    let mut format = None;
    let mut input: Option<ChildStdin> = None;
    let mut bytes = Vec::new();
    let mut filter: Option<Filter> = None;
    // Taken by the players before this one (each one ended: all of it),
    // and the bytes written to this one.
    let mut before = Duration::ZERO;
    let mut written = 0u64;
    while !playback.stopped() {
        let Some(next) = read_chunk(&mut output, &mut bytes)? else {
            break;
        };
        let wanted = tone.get();
        let channels = next.channels as usize;
        if !filter
            .as_ref()
            .is_some_and(|filter| filter.is_for(wanted, next.rate, channels))
        {
            let mut next_filter = Filter::new(wanted, next.rate, channels);
            if let Some(previous) = &filter {
                next_filter.follow(previous);
            }
            filter = Some(next_filter);
        }
        if let Some(filter) = filter.as_mut() {
            filter.process(&mut bytes);
        }
        if format != Some(next) {
            // aplay starts once the format is known (streams tell it
            // late), and again at a new format.
            finish_player(input.take(), playback)?;
            if let Some(previous) = format {
                before += playing_time(written, previous);
            }
            written = 0;
            let mut aplay = spawn_player(programs, next)?;
            input = aplay.stdin.take();
            *lock(&playback.aplay) = Some(aplay);
            format = Some(next);
            if playback.stopped() {
                break;
            }
        }
        let Some(pipe) = input.as_mut() else { break };
        if let Err(error) = pipe.write_all(&bytes) {
            if playback.stopped() {
                break; // aplay killed
            }
            return Err(error).context("aplay");
        }
        written += bytes.len() as u64;
        // Unknown (never on Linux): all of it counted as taken.
        let waiting = rustix::io::ioctl_fionread(&*pipe).unwrap_or(0);
        let taken = before + playing_time(written.saturating_sub(waiting), next);
        playback.played.store(
            u64::try_from(taken.as_nanos()).unwrap_or(u64::MAX),
            Ordering::SeqCst,
        );
    }
    finish_player(input, playback)
}

/// A sound to play: where, from when, what it may reach, the resolutions
/// started ahead by its message, and the cache with the sound to preload if
/// it is to be kept.
struct Job {
    location: String,
    start: Duration,
    reach: Reach,
    ahead: Option<Ahead>,
    cache: Option<(Arc<Cache>, Option<String>)>,
}

/// Plays a sound (blocking), until the end or `stop`.
fn play_blocking(
    job: &Job,
    playback: &Arc<Playback>,
    programs: &Programs,
    tone: &ToneSetting,
) -> Result<()> {
    let location = job.location.as_str();
    let cache = job
        .cache
        .as_ref()
        .map(|(cache, preload)| (cache.as_ref(), preload.as_deref()));
    let (input, feed) = decoder_input(location, job.reach, job.ahead, cache, playback, programs)?;
    let mut decoder = spawn_decoder(programs, location, job.start, input)?;
    let output = decoder.stdout.take().context("decoder output")?;
    *lock(&playback.decoder) = Some(decoder);
    let played = pump(output, playback, programs, tone);
    // A failure, or a `stop` before a child was in its slot.
    if played.is_err() || playback.stopped() {
        kill_child(&playback.aplay);
        kill_child(&playback.decoder);
        wait_child(&playback.aplay);
    }
    let decoded = wait_child(&playback.decoder);
    // Last: curl's pipe is closed (the decoder ended) before curl is
    // stopped.
    let fed = feed.finish();
    played?;
    fed?;
    match decoded {
        Some(status) if status.success() => Ok(()),
        Some(status) => bail!("decoder: {status}"),
        None => bail!("decoder: status unknown"),
    }
}

impl Sound {
    /// A player with other programs (fakes of the tests).
    #[cfg(test)]
    pub fn with_programs(decoder: &[&str], player: &[&str]) -> Sound {
        Sound {
            current: Arc::default(),
            programs: Arc::new(Programs {
                decoder: command_line(decoder),
                player: command_line(player),
                phone: command_line(&["false"]),
                simulated: false,
            }),
            tone: ToneSetting::default(),
            cache: None,
        }
    }

    /// The same player, with another reader of a phone's PCM (a fake).
    #[cfg(test)]
    pub fn with_phone_reader(self, reader: &[&str]) -> Sound {
        let programs = Programs {
            decoder: self.programs.decoder.clone(),
            player: self.programs.player.clone(),
            phone: command_line(reader),
            simulated: self.programs.simulated,
        };
        Sound {
            programs: Arc::new(programs),
            ..self
        }
    }

    /// The player of the rabbit, with its bass and treble, and its cache.
    pub fn with_tone(tone: ToneSetting) -> Sound {
        Sound {
            tone,
            cache: Some(Cache::new(cache::CACHE_DIR)),
            ..Sound::default()
        }
    }

    /// The same player with another cache (the tests).
    #[cfg(test)]
    pub(crate) fn with_cache(self, cache: Arc<Cache>) -> Sound {
        Sound {
            cache: Some(cache),
            ..self
        }
    }

    /// The same player on the simulated hardware: sounds decoded, then
    /// thrown away at their pace by the sink.
    pub fn simulated(self) -> Sound {
        self.simulated_at(SELF)
    }

    /// The same, with nabd-rs at `exe` (the tests use their build).
    pub(crate) fn simulated_at(self, exe: &str) -> Sound {
        Sound {
            programs: Arc::new(Programs::simulated_at(exe)),
            ..self
        }
    }

    /// The bass and treble applied to every sound.
    pub fn tone(&self) -> &ToneSetting {
        &self.tone
    }

    /// Starts a sound of the owner (path or URL), stopping the current one.
    pub fn start(&self, location: &str) {
        self.launch(location, Duration::ZERO, &Options::of_the_owner());
    }

    fn launch(&self, location: &str, start: Duration, options: &Options) -> Arc<Playback> {
        self.stop();
        if self.programs.simulated {
            tracing::info!(location = loggable(location), "sound (simulated)");
        }
        let (done_sender, done) = watch::channel(None);
        let playback = Arc::new(Playback {
            stop: AtomicBool::new(false),
            decoder: Mutex::new(None),
            aplay: Mutex::new(None),
            done,
            played: AtomicU64::new(0),
            curl: OnceLock::new(),
        });
        *lock(&self.current) = Some(Arc::clone(&playback));
        let job = Job {
            location: location.to_owned(),
            start,
            reach: options.reach,
            ahead: options.ahead,
            cache: options
                .cache
                .then(|| self.cache.clone())
                .flatten()
                .map(|cache| (cache, options.preload.clone())),
        };
        let programs = Arc::clone(&self.programs);
        let tone = self.tone.clone();
        let player = Arc::clone(&playback);
        // If the thread does not start, the sender is dropped: Failed.
        let _ = std::thread::Builder::new()
            .name("sound".to_owned())
            .spawn(move || {
                let result = play_blocking(&job, &player, &programs, &tone);
                let outcome = if player.stopped() {
                    Outcome::Stopped
                } else if let Err(error) = result {
                    if let Some(fetch::CurlEnded(Some(code))) = error.downcast_ref() {
                        let _ = player.curl.set(*code);
                    }
                    tracing::warn!(
                        error = format!("{error:#}"),
                        location = loggable(&job.location),
                        "sound"
                    );
                    Outcome::Failed
                } else {
                    Outcome::Played
                };
                let _ = done_sender.send(Some(outcome));
            });
        playback
    }

    /// Whether a sound plays now: started, and neither over nor stopped.
    pub fn is_playing(&self) -> bool {
        lock(&self.current)
            .as_ref()
            .is_some_and(|playback| playback.done.borrow().is_none())
    }

    pub fn stop(&self) {
        if let Some(playback) = lock(&self.current).take() {
            playback.stop();
        }
    }

    /// Waits for the end of the current sound, or `cancel` (then stops it).
    pub async fn wait(&self, cancel: Option<&CancellationToken>) -> Outcome {
        let current = lock(&self.current).clone();
        match current {
            Some(playback) => wait_playback(&playback, cancel).await,
            None => Outcome::Stopped,
        }
    }

    /// Plays sounds of the owner one after the other (until `cancel`);
    /// false if one of them failed.
    pub async fn play_list(
        &self,
        locations: &[String],
        cancel: Option<&CancellationToken>,
    ) -> bool {
        self.play(locations, &Options::of_the_owner(), cancel)
            .await
            .played
    }

    /// The same, the first one from `options.start`, kept in the cache if
    /// `options.cache`; also says where they stopped.
    pub async fn play(
        &self,
        locations: &[String],
        options: &Options,
        cancel: Option<&CancellationToken>,
    ) -> Listened {
        self.stop();
        let mut listened = Listened {
            played: true,
            position: Position {
                sound: 0,
                at: options.start,
            },
            curl: None,
        };
        for (index, location) in locations.iter().enumerate() {
            if cancel.is_some_and(CancellationToken::is_cancelled) {
                break;
            }
            let start = if index == 0 {
                options.start
            } else {
                Duration::ZERO
            };
            let playback = self.launch(location, start, options);
            let outcome = wait_playback(&playback, cancel).await;
            listened.played &= outcome != Outcome::Failed;
            listened.curl = listened.curl.or(playback.curl.get().copied());
            listened.position = match outcome {
                Outcome::Played => Position {
                    sound: index + 1,
                    at: Duration::ZERO,
                },
                _ => Position {
                    sound: index,
                    at: start + playback.played(),
                },
            };
        }
        listened
    }
}

async fn wait_playback(playback: &Playback, cancel: Option<&CancellationToken>) -> Outcome {
    let mut done = playback.done.clone();
    let finished = async {
        match done.wait_for(Option::is_some).await {
            Ok(outcome) => outcome.unwrap_or(Outcome::Failed),
            // The thread of the sound did not start.
            Err(_) => Outcome::Failed,
        }
    };
    match cancel {
        Some(cancel) => {
            tokio::select! {
                outcome = finished => outcome,
                () = cancel.cancelled() => {
                    playback.stop();
                    Outcome::Stopped
                }
            }
        }
        None => finished.await,
    }
}

/// A file read after its ID3v2 tag: positions and length count from the
/// end of the tag, so that a container with its index at the end (m4a)
/// can still seek.
struct AfterTag {
    file: File,
    start: u64,
}

impl Read for AfterTag {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.file.read(buffer)
    }
}

impl Seek for AfterTag {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        let position = match position {
            SeekFrom::Start(offset) => SeekFrom::Start(
                self.start
                    .checked_add(offset)
                    .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?,
            ),
            relative => relative,
        };
        let absolute = self.file.seek(position)?;
        match absolute.checked_sub(self.start) {
            Some(offset) => Ok(offset),
            None => {
                // Into the tag: back to its end.
                self.file.seek(SeekFrom::Start(self.start))?;
                Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "seek before the start of the sound",
                ))
            }
        }
    }
}

impl MediaSource for AfterTag {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        let length = self.file.metadata().ok()?.len();
        Some(length.saturating_sub(self.start))
    }
}

/// The source of the decoder: a file (its ID3v2 tag skipped), or a stream
/// (a pipe), read as it comes.
fn media_source(mut file: File) -> Result<Box<dyn MediaSource>> {
    if !file.metadata()?.is_file() {
        return Ok(Box::new(ReadOnlySource::new(file)));
    }
    let mut header = [0u8; 10];
    let start = match file.read_exact(&mut header) {
        Ok(()) => id3v2_length(&header),
        Err(_) => 0, // shorter than a header: let the decoder judge
    };
    if start == 0 {
        file.rewind()?;
        return Ok(Box::new(file));
    }
    file.seek(SeekFrom::Start(start))?;
    Ok(Box::new(AfterTag { file, start }))
}

/// The decoder of the default track of a container, and its track.
fn track_decoder(format: &dyn FormatReader) -> Result<(u32, Box<dyn AudioDecoder>)> {
    let track = format
        .default_track(TrackType::Audio)
        .context("no audio track")?;
    let parameters = track
        .codec_params
        .as_ref()
        .and_then(|parameters| parameters.audio())
        .context("no audio parameters for the track")?;
    let codecs = symphonia::default::get_codecs();
    // Not gapless: symphonia 0.6 trims an mp3 to its number of frames,
    // only estimated without a Xing header (its end would be lost).
    let options = AudioDecoderOptions::default().gapless(false);
    let decoder = match codecs.make_audio_decoder(parameters, &options) {
        // symphonia 0.6 has no Opus decoder: use symphonia-opus.
        Err(_) if parameters.codec == CODEC_ID_OPUS => {
            symphonia_opus::OpusDecoder::try_new(parameters, &options)
                .map(|decoder| Box::new(decoder) as Box<dyn AudioDecoder>)
        }
        Err(error @ SymphoniaError::Unsupported(_)) => match aac_lc_core(parameters) {
            Some(core) => codecs.make_audio_decoder(&core, &options),
            None => Err(error),
        },
        decoder => decoder,
    }
    .context("no decoder for the track")?;
    Ok((track.id, decoder))
}

/// The parameters of the AAC-LC core of an HE-AAC track (SBR, or SBR and
/// PS, signalled in its configuration), that symphonia refuses: its core
/// is played at half the rate, without the high frequencies (as symphonia
/// 0.5 did). None for any other track.
fn aac_lc_core(parameters: &AudioCodecParameters) -> Option<AudioCodecParameters> {
    use symphonia_common::mpeg::audio::{AudioObjectType, AudioSpecificConfig};
    if parameters.codec != CODEC_ID_AAC {
        return None;
    }
    let config = AudioSpecificConfig::read(parameters.extra_data.as_deref()?).ok()?;
    let core = config.sbr_present
        && config.object_type == AudioObjectType::Lc
        && config.samples == 1024
        && config.channels.is_some();
    core.then(|| {
        // Without a configuration, the decoder takes AAC-LC of 1024
        // samples a frame at this rate and with these channels.
        let mut core = parameters.clone();
        core.extra_data = None;
        core.sample_rate = Some(config.sample_rate);
        core.channels = config.channels;
        core
    })
}

/// A sound being decoded: its format (container) and the decoder of its
/// track.
struct Decoding {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track_id: u32,
    /// After a seek: the packets that end before this timestamp are decoded
    /// (an mp3 frame needs the ones before it) but not played.
    skip_until: Timestamp,
}

impl Decoding {
    /// Opens a sound, its format found from its content (the extension
    /// only helps).
    fn open(source: Box<dyn MediaSource>, extension: Option<&str>) -> Result<Decoding> {
        use symphonia::core::formats::probe::Hint;
        use symphonia::core::io::MediaSourceStream;

        let stream = MediaSourceStream::new(source, Default::default());
        let mut hint = Hint::new();
        if let Some(extension) = extension {
            hint.with_extension(extension);
        }
        let format = symphonia::default::get_probe().probe(
            &hint,
            stream,
            Default::default(),
            Default::default(),
        )?;
        let (track_id, decoder) = track_decoder(format.as_ref())?;
        Ok(Decoding {
            format,
            decoder,
            track_id,
            skip_until: Timestamp::ZERO,
        })
    }

    /// Skips to `seconds` from the start, reading the frames up to there
    /// without decoding them (symphonia's accurate seek: exact whatever the
    /// bit rate, forward on a stream too); false if the sound ends before.
    fn skip_to(&mut self, seconds: f64) -> Result<bool> {
        let to = SeekTo::Time {
            time: Time::try_from_secs_f64(seconds).context("start out of range")?,
            track_id: Some(self.track_id),
        };
        match self.format.seek(SeekMode::Accurate, to) {
            Ok(seeked) => {
                self.decoder.reset();
                self.skip_until = seeked.required_ts;
                Ok(true)
            }
            Err(SymphoniaError::IoError(error)) if error.kind() == io::ErrorKind::UnexpectedEof => {
                Ok(false)
            }
            Err(SymphoniaError::SeekError(SeekErrorKind::OutOfRange)) => Ok(false),
            Err(error) => Err(error).context("seeking"),
        }
    }

    /// The decoder of the new default track (a chained Ogg stream starts a
    /// new one, with its headers).
    fn reset(&mut self) -> Result<()> {
        (self.track_id, self.decoder) = track_decoder(self.format.as_ref())?;
        Ok(())
    }

    /// The next decoded audio, None at the end. A packet that does not
    /// read or decode is skipped, up to MAX_DECODE_FAILURES in a row.
    fn next(&mut self) -> Result<Option<GenericAudioBufferRef<'_>>> {
        let mut failures = 0;
        let mut failed = |error: SymphoniaError| {
            failures += 1;
            if failures >= MAX_DECODE_FAILURES {
                Err(error).context("packets not decodable")
            } else {
                Ok(())
            }
        };
        loop {
            let packet = match self.format.next_packet() {
                Ok(Some(packet)) => packet,
                Ok(None) => return Ok(None),
                Err(SymphoniaError::IoError(error))
                    if error.kind() == io::ErrorKind::UnexpectedEof =>
                {
                    return Ok(None);
                }
                Err(SymphoniaError::ResetRequired) => {
                    // A new stream (chained Ogg): its timestamps start again.
                    self.skip_until = Timestamp::ZERO;
                    self.reset()?;
                    continue;
                }
                // A damaged frame of a radio (ADTS): skipped.
                Err(error @ SymphoniaError::DecodeError(_)) => {
                    failed(error)?;
                    continue;
                }
                Err(error) => return Err(error).context("reading the container"),
            };
            if packet.track_id != self.track_id {
                continue;
            }
            // Decoded once (decoders keep state from packet to packet), the
            // buffer taken back with last_decoded: the borrow checker
            // refuses one returned from inside the loop.
            match self.decoder.decode(&packet).map(|_| ()) {
                Ok(()) if packet.pts.saturating_add(packet.dur) <= self.skip_until => {}
                Ok(()) => return Ok(Some(self.decoder.last_decoded())),
                Err(SymphoniaError::ResetRequired) => self.reset()?,
                Err(error) => failed(error)?,
            }
        }
    }
}

/// Decodes to chunks of PCM (see the module), until the end.
fn decode_to(decoding: &mut Decoding, output: &mut impl Write) -> Result<()> {
    // Reused from one packet to the next.
    let mut samples: Vec<i16> = Vec::new();
    let mut bytes = Vec::new();
    while let Some(decoded) = decoding.next()? {
        if decoded.frames() == 0 {
            continue;
        }
        let spec = decoded.spec();
        let format = Format {
            rate: spec.rate(),
            channels: u32::try_from(spec.channels().count())?,
        };
        decoded.copy_to_vec_interleaved(&mut samples);
        write_chunks(output, format, &samples, &mut bytes)?;
    }
    Ok(())
}

/// Limits the decoder before it reads anything: its address space, no new
/// privileges (curl, aplay or a setuid program never run from it); root
/// was dropped by nabd-rs when it started it.
fn confine() -> Result<()> {
    use rustix::process::{Resource, Rlimit, setrlimit};
    setrlimit(
        Resource::As,
        Rlimit {
            current: Some(DECODER_ADDRESS_SPACE),
            maximum: Some(DECODER_ADDRESS_SPACE),
        },
    )
    .context("limiting the address space")?;
    rustix::thread::set_no_new_privs(true).context("no new privileges")?;
    ensure!(
        !rustix::process::geteuid().is_root(),
        "the decoder does not run as root"
    );
    Ok(())
}

/// `nabd-rs decode`: decodes its standard input to its standard output
/// (chunks of PCM, see the module), from `start` seconds (nothing past
/// the end), confined first.
pub fn decode(extension: Option<&str>, start: Option<f64>) -> Result<()> {
    confine()?;
    let input = File::from(io::stdin().as_fd().try_clone_to_owned()?);
    // Unbuffered: one write per chunk.
    let mut output = File::from(io::stdout().as_fd().try_clone_to_owned()?);
    let mut decoding = Decoding::open(media_source(input)?, extension)?;
    if let Some(start) = start.filter(|start| *start > 0.0)
        && !decoding.skip_to(start)?
    {
        return Ok(());
    }
    decode_to(&mut decoding, &mut output)
}

/// `nabd-rs decode --raw RATE CHANNELS`: the PCM of a phone (S16_LE, from
/// bluealsa-cli) on its standard input, cut into chunks on its standard
/// output, until its end or [`PHONE_SILENCE`] without a byte; confined
/// first.
pub fn decode_raw(rate: u32, channels: u32) -> Result<()> {
    ensure!(
        phone::RATES.contains(&rate) && (1..=2).contains(&channels),
        "unsupported format: {rate} Hz, {channels} channels"
    );
    confine()?;
    let mut input = File::from(io::stdin().as_fd().try_clone_to_owned()?);
    let mut output = File::from(io::stdout().as_fd().try_clone_to_owned()?);
    raw_to(
        &mut input,
        &mut output,
        Format { rate, channels },
        PHONE_SILENCE,
    )
}

/// [`decode_raw`] on any input that can be waited on: whole frames only
/// (an odd byte waits for the next read), the end of the input or
/// `silence` without a byte end it.
fn raw_to(
    input: &mut (impl Read + AsFd),
    output: &mut impl Write,
    format: Format,
    silence: Duration,
) -> Result<()> {
    use rustix::event::{PollFd, PollFlags, Timespec, poll};
    let frame = 2 * format.channels as usize;
    let wait = Timespec::try_from(silence).context("silence")?;
    let mut buffer = vec![0u8; RAW_PIECE];
    let mut filled = 0;
    let mut samples = Vec::new();
    let mut bytes = Vec::new();
    loop {
        let mut fds = [PollFd::new(&*input, PollFlags::IN)];
        match poll(&mut fds, Some(&wait)) {
            Ok(0) => return Ok(()),
            Ok(_) => {}
            Err(rustix::io::Errno::INTR) => continue,
            Err(errno) => return Err(io::Error::from(errno)).context("waiting for the phone"),
        }
        let read = match input.read(&mut buffer[filled..]) {
            Ok(0) => return Ok(()),
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error).context("reading the phone"),
        };
        filled += read;
        let whole = filled / frame * frame;
        if whole == 0 {
            continue;
        }
        samples.clear();
        samples.extend(
            buffer[..whole]
                .chunks_exact(2)
                .map(|pair| i16::from_le_bytes([pair[0], pair[1]])),
        );
        write_chunks(output, format, &samples, &mut bytes)?;
        buffer.copy_within(whole..filled, 0);
        filled -= whole;
    }
}

/// How long `bytes` of S16_LE samples take to play at `format`.
fn playing_time(bytes: u64, format: Format) -> Duration {
    let per_second = 2 * u64::from(format.rate) * u64::from(format.channels);
    let nanos = bytes % per_second * 1_000_000_000 / per_second;
    Duration::from_secs(bytes / per_second) + Duration::from_nanos(nanos)
}

/// `nabd-rs sink`: reads S16_LE samples on its standard input at the pace
/// they would play, as aplay would, and throws them away. After each read,
/// it sleeps until the start plus the playing time of all the bytes read so
/// far, so delays do not add up; after a stall it starts again from now, as
/// aplay would.
pub fn sink(rate: u32, channels: u32) -> Result<()> {
    ensure!(
        (1..=MAX_RATE).contains(&rate) && (1..=MAX_CHANNELS).contains(&channels),
        "unsupported format: {rate} Hz, {channels} channels"
    );
    pace(&mut io::stdin().lock(), Format { rate, channels })
}

/// The pace of [`sink`], on any input.
fn pace(input: &mut impl Read, format: Format) -> Result<()> {
    // Small pieces: the sink takes from the pipe as aplay would, no
    // further ahead than its buffer.
    let mut buffer = vec![0u8; SINK_PIECE];
    let mut total = 0u64;
    let mut started = Instant::now();
    loop {
        let read = match input.read(&mut buffer) {
            Ok(0) => return Ok(()),
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error).context("reading the sound"),
        };
        // The input stalled past the end of what was read: no catching up
        // faster than real time, what was read now plays from now.
        let now = Instant::now();
        if started + playing_time(total, format) < now {
            started = now - playing_time(total, format);
        }
        total += read as u64;
        let deadline = started + playing_time(total, format);
        std::thread::sleep(deadline.saturating_duration_since(Instant::now()));
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// The music of a phone (its address in the path of the PCM) is never
    /// logged but as its prefix; other sounds as they are.
    #[test]
    fn pas_d_adresse_dans_le_journal() {
        let pcm = "/org/bluealsa/hci0/dev_00_00_5E_00_53_01/a2dpsnk/source";
        let resource = format!("bluetooth:44100:2:{pcm}");
        let said = loggable(&resource);
        assert!(
            !said.contains("dev_") && !said.contains("00_00_5E"),
            "{said}"
        );
        assert_eq!(said, "bluetooth:");
        assert_eq!(loggable("http://radio/stream"), "http://radio/stream");
        // Not a file, not a stream.
        assert!(!is_stream(&format!("bluetooth:44100:2:{pcm}")));
    }

    /// The PCM of a phone, in pieces that cut frames: whole frames only in
    /// each chunk, all of them at the end.
    #[test]
    fn telephone_en_morceaux() -> Result<()> {
        let (mut reader, mut writer) = io::pipe()?;
        let format = Format {
            rate: 44_100,
            channels: 2,
        };
        let writing = std::thread::spawn(move || -> io::Result<()> {
            writer.write_all(&[1, 0, 2])?;
            std::thread::sleep(Duration::from_millis(20));
            writer.write_all(&[0, 3, 0, 4, 0, 9])
        });
        let mut output = Vec::new();
        raw_to(&mut reader, &mut output, format, Duration::from_secs(5))?;
        writing.join().map_err(|_| anyhow::anyhow!("writer"))??;
        let mut chunks = output.as_slice();
        let mut bytes = Vec::new();
        let mut all = Vec::new();
        while let Some(read) = read_chunk(&mut chunks, &mut bytes)? {
            assert_eq!(read, format);
            all.extend_from_slice(&bytes);
        }
        // Two frames; the odd byte at the end is no frame.
        assert_eq!(all, [1, 0, 2, 0, 3, 0, 4, 0]);
        Ok(())
    }

    /// A phone paused (its PCM open, no byte): the decoder ends after the
    /// silence, the queue of nabd-rs goes on.
    #[test]
    fn telephone_muet_fin() -> Result<()> {
        let (mut reader, writer) = io::pipe()?;
        let started = Instant::now();
        let mut output = Vec::new();
        raw_to(
            &mut reader,
            &mut output,
            Format {
                rate: 44_100,
                channels: 2,
            },
            Duration::from_millis(100),
        )?;
        assert!(started.elapsed() >= Duration::from_millis(100));
        assert!(output.is_empty());
        drop(writer);
        Ok(())
    }

    #[test]
    fn extensions() {
        assert_eq!(extension("/opt/nabz/donnees/son.m4a"), Some("m4a"));
        assert_eq!(extension("épisode.flac"), Some("flac"));
        assert_eq!(extension("http://radio/flux"), None);
        assert_eq!(extension("http://radio/flux.mp3?x=1"), None);
        assert_eq!(extension("son."), None);
    }

    fn testdata(name: &str) -> String {
        format!("{}/testdata/{name}", env!("CARGO_MANIFEST_DIR"))
    }

    /// The formats decoded from a file, in order, each with its frames
    /// (through the chunks, as nabd-rs reads them).
    fn decoded_path(path: &str) -> Result<Vec<(Format, usize)>> {
        decoded_source(media_source(File::open(path)?)?, extension(path))
    }

    fn decoded_source(
        source: Box<dyn MediaSource>,
        extension: Option<&str>,
    ) -> Result<Vec<(Format, usize)>> {
        let mut decoding = Decoding::open(source, extension)?;
        let mut pcm = Vec::new();
        decode_to(&mut decoding, &mut pcm)?;
        let mut reader = pcm.as_slice();
        let mut bytes = Vec::new();
        let mut formats: Vec<(Format, usize)> = Vec::new();
        while let Some(format) = read_chunk(&mut reader, &mut bytes)? {
            let frames = bytes.len() / 2 / format.channels as usize;
            match formats.last_mut() {
                Some((last, total)) if *last == format => *total += frames,
                _ => formats.push((format, frames)),
            }
        }
        Ok(formats)
    }

    /// Samples decoded from a file of testdata/ (a quarter of a second of
    /// 440 Hz, made by ffmpeg).
    fn decoded(name: &str) -> Result<Vec<(Format, usize)>> {
        decoded_path(&testdata(name))
    }

    const MONO_16K: Format = Format {
        rate: 16_000,
        channels: 1,
    };

    /// The formats of the podcasts: AAC in m4a (its index at the end, as
    /// ffmpeg writes it) or alone (ADTS, as radios send it), Ogg Vorbis,
    /// FLAC; about 4000 frames each (16 kHz).
    #[test]
    fn formats_decoded() -> Result<()> {
        for name in ["son.m4a", "son.aac", "son.ogg", "son.flac"] {
            let formats = decoded(name)?;
            assert_eq!(formats.len(), 1, "{name}: {formats:?}");
            let (format, frames) = formats[0];
            assert_eq!(format, MONO_16K, "{name}");
            assert!((3000..6000).contains(&frames), "{name}: {frames}");
        }
        Ok(())
    }

    /// ADTS of MPEG-2 (its ID bit set: 0xFFF9, as the Catalan radios send
    /// it, at an address in .mp3), joined in the middle of a frame as a
    /// radio is, one frame damaged: decoded as the ADTS of MPEG-4.
    #[test]
    fn adts_mpeg2() -> Result<()> {
        let mut adts = std::fs::read(testdata("son.aac"))?;
        let mut frames = Vec::new();
        let mut start = 0;
        while start + 7 <= adts.len() {
            assert_eq!(adts[start..start + 2], [0xff, 0xf1]);
            adts[start + 1] = 0xf9;
            frames.push(start);
            let length = (usize::from(adts[start + 3] & 0b11) << 11)
                | (usize::from(adts[start + 4]) << 3)
                | (usize::from(adts[start + 5]) >> 5);
            start += length;
        }
        assert_eq!(start, adts.len());
        // A forbidden frequency (index 15) in the header of a frame.
        adts[frames[frames.len() / 2] + 2] |= 0b0011_1100;
        let joined = adts[100..].to_vec();
        let source = Box::new(ReadOnlySource::new(io::Cursor::new(joined)));
        let formats = decoded_source(source, Some("mp3"))?;
        assert_eq!(formats.len(), 1, "{formats:?}");
        let (format, frames) = formats[0];
        assert_eq!(format, MONO_16K);
        assert!((2000..6000).contains(&frames), "{frames}");
        Ok(())
    }

    /// An mp3 after another, the Xing header of the first one kept (its
    /// number of frames then wrong): played to the end of the second one.
    #[test]
    fn mp3_joined_played_to_the_end() -> Result<()> {
        let one = std::fs::read(testdata("son.mp3"))?;
        let single: usize = decoded("son.mp3")?.iter().map(|(_, frames)| frames).sum();
        let joined = [one.as_slice(), one.as_slice()].concat();
        let file = tempfile::NamedTempFile::new()?;
        std::fs::write(file.path(), joined)?;
        let path = file.path().to_str().context("path")?;
        let frames: usize = decoded_path(path)?.iter().map(|(_, frames)| frames).sum();
        assert!(frames >= 2 * single - 1152, "{frames} < 2 × {single}");
        Ok(())
    }

    #[test]
    fn m4a_stereo_48k() -> Result<()> {
        let formats = decoded("stereo48k.m4a")?;
        assert_eq!(formats.len(), 1, "{formats:?}");
        let (format, frames) = formats[0];
        assert_eq!(
            format,
            Format {
                rate: 48_000,
                channels: 2
            }
        );
        assert!((10_000..16_000).contains(&frames), "{frames}");
        Ok(())
    }

    /// Two Ogg Vorbis streams one after the other (as an Icecast radio
    /// sends songs), from a stream or a file: both played, at their own
    /// format.
    #[test]
    fn ogg_chaine_lu_jusqu_au_bout() -> Result<()> {
        let stream = ReadOnlySource::new(File::open(testdata("chaine.ogg"))?);
        ogg_chaine(&decoded_source(Box::new(stream), None)?)?;
        ogg_chaine(&decoded("chaine.ogg")?)
    }

    fn ogg_chaine(formats: &[(Format, usize)]) -> Result<()> {
        let found: Vec<Format> = formats.iter().map(|(format, _)| *format).collect();
        assert_eq!(
            found,
            [
                MONO_16K,
                Format {
                    rate: 22_050,
                    channels: 2
                }
            ]
        );
        assert!((3000..6000).contains(&formats[0].1), "{formats:?}");
        assert!((4000..7500).contains(&formats[1].1), "{formats:?}");
        Ok(())
    }

    /// An m4a after an ID3v2 tag (its index at the end): the decoder still
    /// seeks, from the end of the tag.
    #[test]
    fn m4a_apres_une_balise_id3() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("balise.m4a");
        let mut tagged = b"ID3\x03\x00\x00\x00\x00\x00\x0a".to_vec();
        tagged.extend([0u8; 10]);
        tagged.extend(std::fs::read(testdata("son.m4a"))?);
        std::fs::write(&path, tagged)?;
        let formats = decoded_path(&path.to_string_lossy())?;
        assert_eq!(formats.len(), 1, "{formats:?}");
        assert!((3000..6000).contains(&formats[0].1), "{formats:?}");
        Ok(())
    }

    /// An mp3 whose ID3v2 tag (2.3) holds a cover of `cover` bytes: a
    /// "JPEG" of pseudo-random bytes, false mp3 sync words among them (a
    /// decoder that looks for the first frame in the tag finds them).
    fn mp3_with_cover(cover: usize) -> Result<Vec<u8>> {
        let sound = std::fs::read(testdata("son.mp3"))?;
        let header: [u8; 10] = sound[..10].try_into()?;
        let audio = &sound[usize::try_from(id3v2_length(&header))?..];
        let mut image = vec![0xFF, 0xD8, 0xFF, 0xE0];
        let mut seed = 0x2545_F491_u32;
        while image.len() < cover {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            image.extend_from_slice(&seed.to_be_bytes()[..2]);
            if image.len() % 512 == 0 {
                image.extend_from_slice(&[0xFF, 0xFB, 0x90, 0x64]);
            }
        }
        let mut frame = b"\0image/jpeg\0\x03\0".to_vec();
        frame.extend_from_slice(&image);
        let mut frames = b"APIC".to_vec();
        frames.extend_from_slice(&u32::try_from(frame.len())?.to_be_bytes());
        frames.extend_from_slice(&[0, 0]);
        frames.extend_from_slice(&frame);
        let size = u32::try_from(frames.len())?;
        let mut tagged = b"ID3\x03\x00\x00".to_vec();
        tagged.extend([21, 14, 7, 0].map(|shift| ((size >> shift) & 0x7F) as u8));
        tagged.extend_from_slice(&frames);
        tagged.extend_from_slice(audio);
        Ok(tagged)
    }

    /// An mp3 after an ID3v2 tag of more than 4 KiB (a cover of 8 KiB) is
    /// played, from a file and from a pipe (a radio, a podcast) alike:
    /// pynab stayed silent (pynab PR #505).
    #[test]
    fn mp3_apres_une_grande_pochette() -> Result<()> {
        let tagged = mp3_with_cover(8 * 1024)?;
        let header: [u8; 10] = tagged[..10].try_into()?;
        assert!(id3v2_length(&header) > 8 * 1024);
        let expected = decoded("son.mp3")?;
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("pochette.mp3");
        std::fs::write(&path, &tagged)?;
        assert_eq!(decoded_path(&path.to_string_lossy())?, expected, "file");
        let (reader, mut writer) = io::pipe()?;
        let feeder = std::thread::spawn(move || writer.write_all(&tagged));
        let pipe = File::from(std::os::fd::OwnedFd::from(reader));
        // The error of the decoder first: a decoder that stops early closes
        // the pipe, and the feeder then only says « Broken pipe ».
        let streamed = decoded_source(media_source(pipe)?, None)?;
        feeder.join().map_err(|_| anyhow::anyhow!("feeder"))??;
        assert_eq!(streamed, expected, "pipe");
        Ok(())
    }

    #[test]
    fn positions_apres_la_balise() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("son");
        std::fs::write(&path, b"ID3\x03\x00\x00\x00\x00\x00\x00abcdef")?;
        let mut source = AfterTag {
            file: File::open(&path)?,
            start: 10,
        };
        source.seek(SeekFrom::Start(10))?;
        assert_eq!(source.byte_len(), Some(6));
        assert_eq!(source.seek(SeekFrom::End(-2))?, 4);
        let mut rest = String::new();
        source.read_to_string(&mut rest)?;
        assert_eq!(rest, "ef");
        assert!(source.seek(SeekFrom::Current(-12)).is_err());
        assert_eq!(source.stream_position()?, 0);
        assert!(source.seek(SeekFrom::Start(u64::MAX)).is_err());
        Ok(())
    }

    /// Opus (a quarter of a second of 440 Hz, made by ffmpeg), by
    /// symphonia-opus: at 48 kHz.
    #[test]
    fn opus_decoded() -> Result<()> {
        let formats = decoded("son.opus")?;
        assert_eq!(formats.len(), 1, "{formats:?}");
        let (format, frames) = formats[0];
        assert_eq!(
            format,
            Format {
                rate: 48_000,
                channels: 1
            }
        );
        assert!((11_000..14_000).contains(&frames), "{frames}");
        Ok(())
    }

    /// HE-AAC (made by libfdk_aac, 48 kHz): its AAC-LC core only
    /// ([`aac_lc_core`]), at half the rate, without the high frequencies
    /// (SBR); the length stays right.
    #[test]
    fn he_aac_sans_sbr() -> Result<()> {
        let formats = decoded("he-aac.m4a")?;
        assert_eq!(formats.len(), 1, "{formats:?}");
        let (format, frames) = formats[0];
        assert_eq!(
            format,
            Format {
                rate: 24_000,
                channels: 2
            }
        );
        // Half a second, and the delay of the encoder.
        assert!((12_000..16_000).contains(&frames), "{frames}");
        Ok(())
    }

    #[test]
    fn id3v2_tags() {
        assert_eq!(id3v2_length(b"ID3\x03\x00\x00\x00\x00\x00\x00"), 10);
        assert_eq!(
            id3v2_length(b"ID3\x04\x00\x10\x00\x00\x02\x01"),
            10 + 257 + 10
        );
        assert_eq!(id3v2_length(b"\xff\xfb\x90\x00\x00\x00\x00\x00\x00\x00"), 0);
    }

    fn header(rate: u32, channels: u32, length: u32) -> Vec<u8> {
        [rate, channels, length]
            .iter()
            .flat_map(|field| field.to_le_bytes())
            .collect()
    }

    #[test]
    fn morceaux_du_decodeur_verifies() -> Result<()> {
        let mut bytes = Vec::new();
        for bad in [
            header(0, 1, 2),
            header(16_000, 0, 2),
            header(16_000, 9, 18),
            header(MAX_RATE + 1, 1, 2),
            header(16_000, 1, MAX_CHUNK as u32 + 2),
            header(16_000, 2, 6),
        ] {
            let mut input = [bad.as_slice(), &[0u8; 64]].concat();
            input.truncate(HEADER + 64);
            assert!(read_chunk(&mut input.as_slice(), &mut bytes).is_err());
        }
        // A chunk cut short.
        let short = [header(16_000, 1, 8).as_slice(), &[0u8; 4]].concat();
        assert!(read_chunk(&mut short.as_slice(), &mut bytes).is_err());
        let mut empty: &[u8] = &[];
        assert_eq!(read_chunk(&mut empty, &mut bytes)?, None);
        Ok(())
    }

    #[test]
    fn grands_paquets_decoupes() -> Result<()> {
        let format = Format {
            rate: 48_000,
            channels: 3,
        };
        let samples = vec![7i16; 3 * 400_000];
        let mut output = Vec::new();
        write_chunks(&mut output, format, &samples, &mut Vec::new())?;
        let mut reader = output.as_slice();
        let (mut bytes, mut total, mut chunks) = (Vec::new(), 0, 0);
        while let Some(read) = read_chunk(&mut reader, &mut bytes)? {
            assert_eq!(read, format);
            total += bytes.len();
            chunks += 1;
        }
        assert_eq!((total, chunks), (2 * 3 * 400_000, 3));
        Ok(())
    }

    /// A fake decoder: a shell script (its arguments: "decode …").
    fn shell(script: &str) -> [&str; 4] {
        ["sh", "-c", script, "faux"]
    }

    /// One chunk of 16 kHz mono, 4 bytes: "abcd".
    const ONE_CHUNK: &str = r"printf '\200\076\000\000\001\000\000\000\004\000\000\000abcd'";

    #[tokio::test]
    async fn son_joue_par_aplay_au_format_du_decodeur() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let base = folder.path().display();
        let player = format!(r#"echo "$@" >> {base}/arguments; cat >> {base}/sortie"#);
        let sound = Sound::with_programs(&shell(ONE_CHUNK), &shell(&player));
        let file = folder.path().join("son.mp3");
        std::fs::write(&file, "")?;
        let played = sound
            .play_list(&[file.to_string_lossy().into_owned()], None)
            .await;
        assert!(played);
        let arguments = std::fs::read_to_string(folder.path().join("arguments"))?;
        assert!(arguments.contains("-f S16_LE -r 16000 -c 1"), "{arguments}");
        assert_eq!(std::fs::read(folder.path().join("sortie"))?, b"abcd");
        Ok(())
    }

    /// A new format (a chained Ogg stream): aplay again, at that format.
    #[tokio::test]
    async fn nouveau_format_nouvel_aplay() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let base = folder.path().display();
        let decoder =
            format!(r"{ONE_CHUNK}; printf '\042\126\000\000\002\000\000\000\004\000\000\000efgh'");
        let player = format!(r#"echo "$@" >> {base}/arguments; cat >> {base}/sortie"#);
        let sound = Sound::with_programs(&shell(&decoder), &shell(&player));
        let file = folder.path().join("son.ogg");
        std::fs::write(&file, "")?;
        assert!(
            sound
                .play_list(&[file.to_string_lossy().into_owned()], None)
                .await
        );
        let arguments = std::fs::read_to_string(folder.path().join("arguments"))?;
        let lines: Vec<&str> = arguments.lines().collect();
        assert_eq!(lines.len(), 2, "{arguments}");
        assert!(lines[0].ends_with("-r 16000 -c 1"), "{arguments}");
        assert!(lines[1].ends_with("-r 22050 -c 2"), "{arguments}");
        assert_eq!(std::fs::read(folder.path().join("sortie"))?, b"abcdefgh");
        Ok(())
    }

    #[tokio::test]
    async fn echecs_signales() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let file = folder.path().join("son.mp3");
        std::fs::write(&file, "")?;
        let file = file.to_string_lossy().into_owned();
        let player = shell("cat > /dev/null");
        // The decoder fails (a panic, an unknown format…).
        let sound = Sound::with_programs(&shell("exit 3"), &player);
        assert!(!sound.play_list(std::slice::from_ref(&file), None).await);
        // A garbled chunk.
        let sound = Sound::with_programs(&shell("printf 'nimportequoi'"), &player);
        assert!(!sound.play_list(std::slice::from_ref(&file), None).await);
        // aplay fails (no sound card).
        let sound = Sound::with_programs(&shell(ONE_CHUNK), &shell("exit 1"));
        assert!(!sound.play_list(std::slice::from_ref(&file), None).await);
        // No file.
        let sound = Sound::with_programs(&shell(ONE_CHUNK), &player);
        let missing = folder.path().join("absent.mp3");
        let missing = [missing.to_string_lossy().into_owned()];
        let listened = sound.play(&missing, &Options::of_the_owner(), None).await;
        assert!(!listened.played);
        assert_eq!(listened.curl, None);
        // A stream that curl cannot open (its name resolves nowhere): the
        // exit code, for the interface; the file after it is played all the
        // same.
        let streams = ["http://radio.nulle-part.test/flux".to_owned(), file];
        let listened = sound.play(&streams, &Options::of_the_owner(), None).await;
        assert!(!listened.played);
        assert_eq!(listened.curl, Some(6));
        Ok(())
    }

    /// A server of a stream that never answers (here, a secure connection
    /// whose handshake never comes: the connection of curl includes it):
    /// curl gives up after [`STREAM_CONNECT_S`] (code 28), in time for the
    /// wait of the Listen button.
    #[tokio::test]
    async fn flux_muet_abandonne_a_temps() -> Result<()> {
        // Connected by the system, never read: no handshake.
        let silent = std::net::TcpListener::bind("127.0.0.1:0")?;
        let port = silent.local_addr()?.port();
        let sound = Sound::with_programs(&shell(ONE_CHUNK), &shell("cat > /dev/null"));
        let stream = [format!("https://muet.internet.test:{port}/flux")];
        let started = Instant::now();
        let listened = sound.play(&stream, &Options::of_the_owner(), None).await;
        let waited = started.elapsed();
        assert!(!listened.played);
        assert_eq!(listened.curl, Some(28));
        assert!(
            waited < Duration::from_secs(STREAM_CONNECT_S + 2),
            "{waited:?}"
        );
        drop(silent);
        Ok(())
    }

    /// A stream whose name the resolver never answers: not resolved (code
    /// 6) after [`STREAM_RESOLVE`], in time for the wait of the Listen
    /// button, not after the long wait of a sound kept in the cache.
    #[tokio::test]
    async fn flux_sans_resolveur_abandonne_a_temps() {
        let sound = Sound::with_programs(&shell(ONE_CHUNK), &shell("cat > /dev/null"));
        let stream = ["https://radio.sourd.test/flux".to_owned()];
        let started = Instant::now();
        let listened = sound.play(&stream, &Options::of_the_owner(), None).await;
        let waited = started.elapsed();
        assert!(!listened.played);
        assert_eq!(listened.curl, Some(6));
        assert!(
            STREAM_RESOLVE <= waited && waited < STREAM_RESOLVE + Duration::from_secs(2),
            "{waited:?}"
        );
    }

    /// The music of a phone: bluealsa-cli opens its PCM, the decoder takes
    /// it raw at its format, aplay plays it.
    #[tokio::test]
    async fn telephone_joue_comme_une_radio() -> Result<()> {
        let folder = tempfile::tempdir()?;
        // As root (the release CI), the reader and the decoder run as nobody:
        // they must be able to write their traces here.
        std::fs::set_permissions(
            folder.path(),
            std::os::unix::fs::PermissionsExt::from_mode(0o777),
        )?;
        let base = folder.path().display();
        let decoder = format!(r#"echo "$@" > {base}/decodeur; cat > {base}/pcm; {ONE_CHUNK}"#);
        let reader = format!(r#"echo "$@" > {base}/lecteur; printf 'abcd'"#);
        let player = shell("cat > /dev/null");
        let sound =
            Sound::with_programs(&shell(&decoder), &player).with_phone_reader(&shell(&reader));
        let resource = "bluetooth:44100:2:/org/bluealsa/hci0/dev_00_00_5E_00_53_01/a2dpsnk/source";
        assert!(sound.play_list(&[resource.to_owned()], None).await);
        assert_eq!(
            std::fs::read_to_string(folder.path().join("lecteur"))?.trim(),
            "open /org/bluealsa/hci0/dev_00_00_5E_00_53_01/a2dpsnk/source"
        );
        assert_eq!(
            std::fs::read_to_string(folder.path().join("decodeur"))?.trim(),
            "decode --raw 44100 2"
        );
        assert_eq!(std::fs::read(folder.path().join("pcm"))?, b"abcd");
        // bluealsa-cli missing: the sound fails, nothing hangs.
        let sound = Sound::with_programs(&shell(&decoder), &player)
            .with_phone_reader(&["/nonexistent/bluealsa-cli"]);
        assert!(!sound.play_list(&[resource.to_owned()], None).await);
        Ok(())
    }

    /// The command line of aplay on the rabbit, and that of the sink on
    /// the simulated hardware.
    #[test]
    fn lignes_du_lecteur() -> Result<()> {
        let arguments = |programs: &Programs| -> Result<Vec<String>> {
            let command = player_command(programs, MONO_16K)?;
            Ok(std::iter::once(command.get_program())
                .chain(command.get_args())
                .map(|word| word.to_string_lossy().into_owned())
                .collect())
        };
        assert_eq!(
            arguments(&Programs::default())?.join(" "),
            "aplay -q -D plughw:CARD=tagtagtagsound -t raw -f S16_LE -r 16000 -c 1"
        );
        assert_eq!(
            arguments(&Programs::simulated())?.join(" "),
            "/proc/self/exe sink -t raw -f S16_LE -r 16000 -c 1"
        );
        Ok(())
    }

    /// An input that stalls (a radio buffering): the sink starts again from
    /// now, it does not hurry to catch up.
    #[test]
    fn puits_apres_une_attente() -> Result<()> {
        struct Stalling(Vec<Duration>);
        impl Read for Stalling {
            fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
                let Some(stall) = self.0.pop() else {
                    return Ok(0);
                };
                std::thread::sleep(stall);
                buffer[..1600].fill(0);
                Ok(1600)
            }
        }
        // 0.1 s of 8 kHz mono, a stall of 0.2 s, then 0.1 s more.
        let format = Format {
            rate: 8000,
            channels: 1,
        };
        let started = Instant::now();
        pace(
            &mut Stalling(vec![Duration::from_millis(200), Duration::ZERO]),
            format,
        )?;
        let elapsed = started.elapsed();
        assert!(
            (Duration::from_millis(390)..Duration::from_millis(800)).contains(&elapsed),
            "{elapsed:?}"
        );
        Ok(())
    }

    #[test]
    fn temps_de_jeu() {
        let stereo = Format {
            rate: 48_000,
            channels: 2,
        };
        assert_eq!(playing_time(0, MONO_16K), Duration::ZERO);
        assert_eq!(playing_time(32_000, MONO_16K), Duration::from_secs(1));
        assert_eq!(playing_time(16_000, MONO_16K), Duration::from_millis(500));
        assert_eq!(playing_time(2, MONO_16K), Duration::from_nanos(62_500));
        // Ten hours, to the frame.
        let ten_hours = 10 * 3600 * 192_000;
        assert_eq!(playing_time(ten_hours, stereo), Duration::from_secs(36_000));
        assert_eq!(
            playing_time(ten_hours + 4, stereo),
            Duration::from_secs(36_000) + Duration::from_nanos(20_833)
        );
    }

    /// nabd-rs itself, the real decoder and the sink: cargo builds it
    /// beside the unit tests because the package has integration tests
    /// (tests/); `CARGO_BIN_EXE_nabd-rs` only exists for those.
    pub(crate) fn nabd_rs() -> Result<String> {
        let exe = std::env::current_exe()?;
        let binary = exe
            .parent()
            .and_then(std::path::Path::parent)
            .context("target dir")?
            .join("nabd-rs");
        ensure!(
            binary.is_file(),
            "{}: nabd-rs not built: run `cargo test` on the package, its tests/ build it",
            binary.display()
        );
        Ok(binary.to_string_lossy().into_owned())
    }

    /// On the simulated hardware: a real sound (a quarter of a second)
    /// through the real decoder and the sink, played in about its own
    /// duration.
    #[tokio::test]
    async fn son_simule_au_rythme_du_son() -> Result<()> {
        let sound = Sound::default().simulated_at(&nabd_rs()?);
        let started = std::time::Instant::now();
        assert!(sound.play_list(&[testdata("son.ogg")], None).await);
        let elapsed = started.elapsed();
        assert!(
            (Duration::from_millis(180)..Duration::from_millis(1500)).contains(&elapsed),
            "{elapsed:?}"
        );
        // An unreadable sound still fails.
        let not_a_sound = format!("{}/Cargo.toml", env!("CARGO_MANIFEST_DIR"));
        assert!(!sound.play_list(&[not_a_sound], None).await);
        Ok(())
    }

    /// A sound started further in (3 s of mp3, from 2 s): only its end
    /// plays; past its end, nothing, and it is played; stopped, it says
    /// where (the rank of the sound, the time reached in it).
    #[tokio::test]
    async fn son_commence_plus_loin() -> Result<()> {
        let sound = Sound::default().simulated_at(&nabd_rs()?);
        let sounds = [testdata("son.mp3"), testdata("son.mp3")];
        let from = |start: u64| Options {
            start: Duration::from_millis(start),
            ..Options::default()
        };
        let started = Instant::now();
        let listened = sound.play(&sounds[..1], &from(2000), None).await;
        let elapsed = started.elapsed();
        assert!(
            (Duration::from_millis(800)..Duration::from_millis(2200)).contains(&elapsed),
            "{elapsed:?}"
        );
        assert_eq!(
            listened,
            Listened {
                played: true,
                position: Position {
                    sound: 1,
                    at: Duration::ZERO
                },
                curl: None,
            }
        );
        let started = Instant::now();
        let listened = sound.play(&sounds[..1], &from(3_600_000), None).await;
        assert!(started.elapsed() < Duration::from_millis(800));
        assert!(listened.played);
        // Stopped after about half a second of the second sound.
        let cancel = CancellationToken::new();
        let stopping = async {
            tokio::time::sleep(Duration::from_millis(1500)).await;
            cancel.cancel();
        };
        let options = from(2000);
        let (listened, ()) = tokio::join!(sound.play(&sounds, &options, Some(&cancel)), stopping);
        assert!(listened.played);
        assert_eq!(listened.position.sound, 1);
        let at = listened.position.at;
        assert!(
            (Duration::from_millis(200)..Duration::from_millis(1000)).contains(&at),
            "{at:?}"
        );
        Ok(())
    }

    /// A sound to keep: read at its address through the cache, from 2 s;
    /// kept there for the next time, read then as a file.
    #[tokio::test]
    async fn son_garde_dans_le_cache() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let server =
            super::super::cache::tests::serve(std::fs::read(testdata("son.mp3"))?, Vec::new())?;
        let sound = Sound::default()
            .simulated_at(&nabd_rs()?)
            .with_cache(super::super::cache::tests::cache(folder.path()));
        let options = Options {
            start: Duration::from_secs(2),
            cache: true,
            preload: None,
            reach: Reach::House,
            ahead: None,
        };
        let address = [server.address.clone()];
        for _ in 0..2 {
            let started = Instant::now();
            assert!(sound.play(&address, &options, None).await.played);
            let elapsed = started.elapsed();
            assert!(
                (Duration::from_millis(800)..Duration::from_millis(2500)).contains(&elapsed),
                "{elapsed:?}"
            );
        }
        let files: Vec<_> = std::fs::read_dir(folder.path())?.flatten().collect();
        assert_eq!(files.len(), 1, "{files:?}");
        assert_eq!(
            std::fs::read(files[0].path())?,
            std::fs::read(testdata("son.mp3"))?
        );
        // Not kept: no file more.
        let other =
            super::super::cache::tests::serve(std::fs::read(testdata("son.mp3"))?, Vec::new())?;
        assert!(
            sound
                .play(
                    std::slice::from_ref(&other.address),
                    &Options::of_the_owner(),
                    None
                )
                .await
                .played
        );
        assert_eq!(std::fs::read_dir(folder.path())?.count(), 1);
        Ok(())
    }

    /// A sound of a third-party service at an address of the house (here
    /// 127.0.0.1, written as such) is never read: neither at its address,
    /// nor in the cache where the owner kept it.
    #[tokio::test]
    async fn son_d_un_service_jamais_maison() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let server =
            super::super::cache::tests::serve(std::fs::read(testdata("son.mp3"))?, Vec::new())?;
        let sound = Sound::default()
            .simulated_at(&nabd_rs()?)
            .with_cache(super::super::cache::tests::cache(folder.path()));
        let address = [server.address.clone()];
        let service = Options {
            cache: true,
            ..Options::default()
        };
        assert!(!sound.play(&address, &service, None).await.played);
        assert_eq!(std::fs::read_dir(folder.path())?.count(), 0);
        let owner = Options {
            reach: Reach::House,
            ..service.clone()
        };
        assert!(sound.play(&address, &owner, None).await.played);
        assert_eq!(std::fs::read_dir(folder.path())?.count(), 1);
        assert!(!sound.play(&address, &service, None).await.played);
        assert!(!sound.play(&address, &Options::default(), None).await.played);
        Ok(())
    }

    /// The sink: at the pace of its input (0.2 s of 8 kHz mono, in pieces),
    /// exits 0 at the end of its input; refuses a rate or channel count that
    /// is 0, missing or out of bounds.
    #[test]
    fn puits() -> Result<()> {
        let binary = nabd_rs()?;
        let sink = |arguments: &[&str]| {
            let mut command = Command::new(&binary);
            command
                .args(["sink", "-t", "raw", "-f", "S16_LE"])
                .args(arguments)
                .stdin(Stdio::piped());
            command
        };
        let started = std::time::Instant::now();
        let mut child = sink(&["-r", "8000", "-c", "1"]).spawn()?;
        let mut input = child.stdin.take().context("stdin")?;
        for _ in 0..4 {
            input.write_all(&[0u8; 800])?;
            std::thread::sleep(Duration::from_millis(10));
        }
        drop(input);
        assert!(child.wait()?.success());
        let elapsed = started.elapsed();
        assert!(
            (Duration::from_millis(190)..Duration::from_millis(1000)).contains(&elapsed),
            "{elapsed:?}"
        );
        for arguments in [
            &["-r", "0", "-c", "1"][..],
            &["-r", "8000", "-c", "0"],
            &["-c", "1"],
            &["-r", "8000"],
            &["-r", "384001", "-c", "1"],
            &["-r", "8000", "-c", "9"],
        ] {
            let status = sink(arguments).stdin(Stdio::null()).status()?;
            assert!(!status.success(), "{arguments:?}");
        }
        Ok(())
    }

    /// `stop` kills the decoder and aplay at once; a stopped sound is not
    /// a failure.
    #[tokio::test]
    async fn arret_immediat() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let file = folder.path().join("son.mp3");
        std::fs::write(&file, "")?;
        let file = file.to_string_lossy().into_owned();
        let decoder = format!("{ONE_CHUNK}; exec sleep 30");
        let sound = Sound::with_programs(&shell(&decoder), &shell("exec sleep 30"));
        for cancel in [false, true] {
            assert!(!sound.is_playing());
            let playback = sound.launch(&file, Duration::ZERO, &Options::default());
            tokio::time::sleep(Duration::from_millis(200)).await;
            assert!(sound.is_playing());
            let started = std::time::Instant::now();
            if cancel {
                let token = CancellationToken::new();
                token.cancel();
                assert_eq!(sound.wait(Some(&token)).await, Outcome::Stopped);
            } else {
                sound.stop();
            }
            // The thread of the sound ends with its children.
            assert_eq!(wait_playback(&playback, None).await, Outcome::Stopped);
            assert!(started.elapsed() < Duration::from_secs(5));
            assert!(!sound.is_playing());
        }
        Ok(())
    }
}
