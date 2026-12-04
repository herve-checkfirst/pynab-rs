//! Sound: mp3 and wav files, or radio streams (http), decoded here
//! (symphonia, pure Rust) and played by aplay on the rabbit's card
//! (pynab: nabd/sound_alsa.py). One sound at a time: starting a sound stops
//! the current one.

use std::io::Write;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result, bail};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

/// The card of the TagTagTag (wm8960); aplay converts rate and channels.
pub const DEVICE: &str = "plughw:CARD=tagtagtagsound";

struct Playback {
    stop: AtomicBool,
    aplay: Mutex<Option<Child>>,
    done: watch::Receiver<bool>,
}

impl Playback {
    fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(child) = self
            .aplay
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_mut()
        {
            let _ = child.kill();
        }
    }
}

#[derive(Clone, Default)]
pub struct Sound {
    current: Arc<Mutex<Option<Arc<Playback>>>>,
}

/// curl reading a radio stream; stopped and reaped when dropped.
struct Download(Child);

impl Drop for Download {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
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

/// Arguments of curl for a radio stream: http(s) only, redirects included
/// (a stream must not reach file:// or other protocols), at most 3 of them,
/// no globbing of the URL.
fn curl_arguments(location: &str) -> [&str; 12] {
    [
        "-sfL",
        "--globoff",
        "--proto",
        "=http,https",
        "--proto-redir",
        "=http,https",
        "--max-redirs",
        "3",
        "--max-time",
        "86400",
        "--",
        location,
    ]
}

fn source(location: &str) -> Result<(Box<dyn symphonia::core::io::MediaSource>, Option<Download>)> {
    use std::io::{Read, Seek, SeekFrom};
    use symphonia::core::io::ReadOnlySource;
    if location.starts_with("http://") || location.starts_with("https://") {
        // A radio stream: curl reads it, symphonia decodes as it comes.
        let mut curl = Command::new("curl")
            .args(curl_arguments(location))
            .stdout(Stdio::piped())
            .spawn()
            .context("curl")?;
        let output = curl.stdout.take().context("curl output")?;
        return Ok((Box::new(ReadOnlySource::new(output)), Some(Download(curl))));
    }
    let mut file = std::fs::File::open(location).with_context(|| format!("opening {location}"))?;
    let mut header = [0u8; 10];
    let skip = match file.read_exact(&mut header) {
        Ok(()) => id3v2_length(&header),
        Err(_) => 0, // shorter than a header: let the decoder judge
    };
    if skip == 0 {
        file.rewind()?;
        return Ok((Box::new(file), None));
    }
    file.seek(SeekFrom::Start(skip))?;
    Ok((Box::new(ReadOnlySource::new(file)), None))
}

/// Decodes and plays (blocking), until the end or `stop`.
fn play_blocking(location: &str, playback: &Playback) -> Result<()> {
    use symphonia::core::audio::SampleBuffer;
    use symphonia::core::codecs::DecoderOptions;
    use symphonia::core::formats::FormatOptions;
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::MetadataOptions;
    use symphonia::core::probe::Hint;

    // Dropped last: the stream (curl's pipe) closes before curl is stopped.
    let (source, _download) = source(location)?;
    let stream = MediaSourceStream::new(source, Default::default());
    let mut hint = Hint::new();
    if let Some(extension) = location.rsplit('.').next().filter(|e| e.len() <= 4) {
        hint.with_extension(extension);
    }
    let probed = symphonia::default::get_probe().format(
        &hint,
        stream,
        &FormatOptions::default(),
        &MetadataOptions::default(),
    )?;
    let mut format = probed.format;
    let Some(track) = format.default_track() else {
        bail!("no audio track")
    };
    let track_id = track.id;
    let mut decoder =
        symphonia::default::get_codecs().make(&track.codec_params, &DecoderOptions::default())?;
    let mut input: Option<std::process::ChildStdin> = None;
    // Reused from one packet to the next.
    let mut samples: Option<SampleBuffer<i16>> = None;
    let mut bytes: Vec<u8> = Vec::new();
    while !playback.stop.load(Ordering::SeqCst) {
        let Ok(packet) = format.next_packet() else {
            break;
        };
        if packet.track_id() != track_id {
            continue;
        }
        let Ok(decoded) = decoder.decode(&packet) else {
            continue;
        };
        let spec = *decoded.spec();
        let needed = decoded.capacity() * spec.channels.count();
        let buffer = match &mut samples {
            Some(buffer) if buffer.capacity() >= needed => buffer,
            _ => samples.insert(SampleBuffer::new(decoded.capacity() as u64, spec)),
        };
        buffer.copy_interleaved_ref(decoded);
        if input.is_none() {
            // aplay starts once the format is known (streams tell it late):
            // the one of the first decoded packet.
            let mut aplay = Command::new("aplay")
                .args(["-q", "-D", DEVICE, "-t", "raw", "-f", "S16_LE"])
                .args([
                    "-r",
                    &spec.rate.to_string(),
                    "-c",
                    &spec.channels.count().to_string(),
                ])
                .stdin(Stdio::piped())
                .spawn()
                .context("aplay")?;
            input = aplay.stdin.take();
            *playback
                .aplay
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(aplay);
            if playback.stop.load(Ordering::SeqCst) {
                break;
            }
        }
        bytes.clear();
        bytes.extend(
            buffer
                .samples()
                .iter()
                .flat_map(|sample| sample.to_le_bytes()),
        );
        let Some(pipe) = input.as_mut() else { break };
        if pipe.write_all(&bytes).is_err() {
            break; // aplay killed (stop)
        }
    }
    drop(input);
    if let Some(mut aplay) = playback
        .aplay
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take()
    {
        let _ = aplay.wait();
    }
    Ok(())
}

impl Sound {
    /// Starts a sound (path or URL), stopping the current one.
    pub fn start(&self, location: &str) {
        self.stop();
        let (done_sender, done) = watch::channel(false);
        let playback = Arc::new(Playback {
            stop: AtomicBool::new(false),
            aplay: Mutex::new(None),
            done,
        });
        *self
            .current
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Arc::clone(&playback));
        let location = location.to_owned();
        let _ = std::thread::Builder::new()
            .name("sound".to_owned())
            .spawn(move || {
                if let Err(error) = play_blocking(&location, &playback) {
                    tracing::warn!(%error, location, "sound");
                }
                let _ = done_sender.send(true);
            });
    }

    pub fn stop(&self) {
        if let Some(playback) = self
            .current
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
        {
            playback.stop();
        }
    }

    /// Waits for the end of the current sound, or `cancel` (then stops it).
    pub async fn wait(&self, cancel: Option<&CancellationToken>) {
        let current = self
            .current
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        let Some(playback) = current else { return };
        let mut done = playback.done.clone();
        let finished = done.wait_for(|done| *done);
        match cancel {
            Some(cancel) => {
                tokio::select! {
                    _ = finished => {}
                    () = cancel.cancelled() => playback.stop(),
                }
            }
            None => {
                let _ = finished.await;
            }
        }
    }

    /// Plays sounds one after the other (until `cancel`).
    pub async fn play_list(&self, locations: &[String], cancel: Option<&CancellationToken>) {
        self.stop();
        for location in locations {
            if cancel.is_some_and(CancellationToken::is_cancelled) {
                break;
            }
            self.start(location);
            self.wait(cancel).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curl_reste_en_http() {
        let arguments = curl_arguments("http://radio/stream?a=[1]");
        for pair in [
            ["--proto", "=http,https"],
            ["--proto-redir", "=http,https"],
            ["--max-redirs", "3"],
        ] {
            assert!(arguments.windows(2).any(|window| window == pair));
        }
        assert!(arguments.contains(&"--globoff"));
        assert_eq!(
            arguments[arguments.len() - 2..],
            ["--", "http://radio/stream?a=[1]"]
        );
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
}
