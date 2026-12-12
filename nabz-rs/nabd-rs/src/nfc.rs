//! NFC reader of the 2022 cards (/dev/nfc0, st25r391x driver), nfcdev
//! protocol (pynfcdev), and the reading/writing of the Nabaztag tags
//! (pynab: nabd/rfid_nfc_dev.py).
//!
//! A message is a header (type: u8, payload length: u16, little-endian)
//! followed by the payload. One thread reads the device; another runs the
//! reader, procedurally:
//!
//!   discover (all protocols, select) --tag--> read, report "detected"
//!     ^                                          |
//!     |                                          v
//!     +--- report "removed" <-- 1.5 s without seeing it (discover its
//!                               protocol only, without selecting)
//!
//! A write request (rfid_write packet) interrupts discovery or removal
//! detection: select the tag, write, then wait for its removal as after a
//! read. Discovering again would report the written tag as a new one, and
//! the services would run its new action at once: the sleep tag put the
//! rabbit to sleep while it was being written (pynab #389). A failed write
//! goes back to discovery.
//!
//! While the microphone records (a voice command, a take of the microphone
//! check), the discovery is paused ([`Reader::pause`]): the field of the
//! reader disturbs the left microphone (pynab #413). The reader goes idle,
//! as between two discoveries, and starts again once the pause ends; a tag
//! on the nose meanwhile is still followed (its removal reported, never a
//! new detection), a write request waits.

use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use serde_json::{Map, Value, json};
use tokio::sync::{mpsc::UnboundedSender, oneshot};

use crate::ndef::{self, Record, TagData};

pub const DEVICE: &str = "/dev/nfc0";

const IDLE_MODE_REQUEST: u8 = 2;
const IDLE_MODE_ACKNOWLEDGE: u8 = 3;
const DISCOVER_MODE_REQUEST: u8 = 4;
const DETECTED_TAG: u8 = 5;
const SELECT_TAG: u8 = 6;
const SELECTED_TAG: u8 = 7;
const TRANSCEIVE_FRAME_REQUEST: u8 = 8;
const TRANSCEIVE_FRAME_RESPONSE: u8 = 9;

// Transceive flags.
const NOCRC_RX: u8 = 1 << 5;
const NOPAR_RX: u8 = 1 << 6;
const BITS: u8 = 1 << 2;
const TX_ONLY: u8 = 1 << 3;
const ERROR: u8 = 1 << 7;

const DISCOVER_SELECT: u8 = 1;

// Tag types (NFCTagType of pynfcdev, TagTechnology of pynab).
pub const TYPE_T2T: u8 = 2;
const TYPE_ISO14443B: u8 = 16;
pub const TYPE_ST25TB: u8 = 17;
pub const TECHNOLOGIES: [(u8, &str); 9] = [
    (1, "iso14443a"),
    (2, "iso14443a_t2t"),
    (3, "iso14443a_mifare_classic"),
    (4, "iso14443a_nfcdep"),
    (6, "iso14443a_t4t"),
    (7, "iso14443a_t4t_nfcdep"),
    (8, "iso14443a_t1t"),
    (16, "iso14443b"),
    (17, "st25tb"),
];
/// Every protocol (NFCTagProtocol.ALL): one bit per tag type, plus
/// ISO14443A4 (bit 5).
const ALL_PROTOCOLS: u64 = (1 << 1)
    | (1 << 2)
    | (1 << 3)
    | (1 << 4)
    | (1 << 5)
    | (1 << 6)
    | (1 << 7)
    | (1 << 16)
    | (1 << 17)
    | (1 << 24);

// Support flags (TagFlags of pynab).
pub const CLEAR: u8 = 1;
pub const FORMATTED: u8 = 2;
pub const READONLY: u8 = 4;
pub const FOREIGN_DATA: u8 = 8;
pub const UNKNOWN_PICC: u8 = 16;

const REMOVED_TIMEOUT: Duration = Duration::from_millis(1500);
/// Answer of the reader to a frame or an idle request.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(2);
/// How often waits look at write requests.
const TICK: Duration = Duration::from_millis(200);

/// Discovery mask of a tag type (all protocols for a type out of the mask).
fn protocol_mask(kind: u8) -> u64 {
    1u64.checked_shl(u32::from(kind)).unwrap_or(ALL_PROTOCOLS)
}

pub fn is_iso14443a(kind: u8) -> bool {
    matches!(kind, 1..=4 | 6 | 7)
}

/// Is `length` a possible UID length for this tag type (4, 7 or 10 bytes
/// in ISO 14443-A, 8 for ST25TB, a 4-byte PUPI in ISO 14443-B)?
pub fn valid_uid_length(kind: u8, length: usize) -> bool {
    if is_iso14443a(kind) {
        matches!(length, 4 | 7 | 10)
    } else if kind == TYPE_ST25TB {
        length == 8
    } else {
        kind == TYPE_ISO14443B && length == 4
    }
}

pub fn technology_name(kind: u8) -> &'static str {
    TECHNOLOGIES
        .iter()
        .find(|(k, _)| *k == kind)
        .map_or("unknown", |(_, name)| name)
}

pub fn technology_kind(name: &str) -> Option<u8> {
    TECHNOLOGIES
        .iter()
        .find(|(_, n)| n.eq_ignore_ascii_case(name))
        .map(|(kind, _)| *kind)
}

/// A tag seen by the reader.
#[derive(Debug, Clone, PartialEq)]
pub struct Tag {
    pub kind: u8,
    /// Identifier as the reader gives it (pynfcdev: tag_id()).
    pub id: Vec<u8>,
    /// Details given to the services (sak, ats…).
    pub info: Map<String, Value>,
}

fn hex_spaced(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Tag of a DETECTED_TAG or SELECTED_TAG payload.
pub fn parse_tag(payload: &[u8]) -> Result<Tag> {
    let (&kind, packed) = payload.split_first().context("empty tag info")?;
    let mut info = Map::new();
    let id = match kind {
        TYPE_ST25TB => packed.get(..8).context("short ST25TB info")?.to_vec(),
        // ISO 14443-A: atqa (2), sak, uid length, uid (10), ats length, ats.
        _ if is_iso14443a(kind) => {
            info.insert(
                "sak".to_owned(),
                json!(packed.get(2).context("short tag info")?),
            );
            if matches!(kind, 6 | 7) {
                let length = usize::from(*packed.get(14).context("short ats")?);
                info.insert(
                    "ats".to_owned(),
                    json!(hex_spaced(
                        packed.get(15..15 + length).context("short ats")?
                    )),
                );
            }
            let length = usize::from(*packed.get(3).context("short tag info")?);
            packed.get(4..4 + length).context("short uid")?.to_vec()
        }
        // ISO 14443-B: pupi, application data, protocol info.
        _ => {
            if let (Some(data), Some(protocol)) = (packed.get(4..8), packed.get(8..11)) {
                info.insert("application_data".to_owned(), json!(hex_spaced(data)));
                info.insert("protocol_info".to_owned(), json!(hex_spaced(protocol)));
            }
            packed.get(..4).unwrap_or_default().to_vec()
        }
    };
    Ok(Tag { kind, id, info })
}

/// UID shown by pynab (reversed for ST25TB), as bytes.
pub fn uid(kind: u8, id: &[u8]) -> Vec<u8> {
    let mut uid = id.to_vec();
    if kind == TYPE_ST25TB {
        uid.reverse();
    }
    uid
}

pub fn format_uid(uid: &[u8]) -> String {
    uid.iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<Vec<_>>()
        .join(":")
}

/// ST25TB model from the UID (as received, little-endian); pynab only
/// reads the ST tags it knows.
pub fn st25tb_model(id: &[u8]) -> Option<&'static str> {
    let [.., third, 0x02, 0xD0] = id else {
        return None;
    };
    match third & 0xFC {
        0b0001_1000 => Some("SRI512"),
        0b0011_0000 => Some("SRT512"),
        0b0001_1100 => Some("SRI4K"),
        0b0000_1100 => Some("SRIX4K"),
        0b0011_1100 => Some("SRIX2K"),
        _ => None,
    }
}

/// Data and flags of a ST25TB tag: blocks 7-15 then the system block 255.
pub fn decode_st25tb(data: &[u8]) -> (Option<TagData>, u8) {
    let mut flags = 0;
    let system = data
        .get(36..40)
        .map(|bytes| u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]));
    if system.is_some_and(|system| system & 0xFF80_0000 != 0xFF80_0000) {
        flags |= READONLY;
    }
    let user = data.get(..36).unwrap_or(data);
    if TagData::is_signed(user) {
        return (TagData::decode(user), flags | FORMATTED);
    }
    flags |= if user.iter().any(|byte| *byte != 0xFF) {
        FOREIGN_DATA
    } else {
        CLEAR
    };
    (None, flags)
}

/// Data and flags of a T2T tag from its NDEF messages.
pub fn decode_t2t(messages: &[Option<Vec<Record>>], locked: bool) -> (Option<TagData>, u8) {
    let mut flags = if locked { READONLY } else { 0 };
    let records: Vec<&Record> = messages.iter().flatten().flatten().collect();
    if records.is_empty() {
        return (None, flags | CLEAR);
    }
    match records
        .iter()
        .find(|r| r.tnf == ndef::TNF_EXTERNAL && r.kind == ndef::NABAZTAG_TYPE)
    {
        Some(record) => {
            flags |= FORMATTED;
            (TagData::decode(&record.payload), flags)
        }
        None => (None, flags | FOREIGN_DATA),
    }
}

/// NDEF records as pynab exports them in tag_info.
fn exported_records(messages: &[Option<Vec<Record>>]) -> Vec<Value> {
    messages
        .iter()
        .flatten()
        .flatten()
        .map(|record| {
            let hex = |bytes: &[u8]| {
                bytes
                    .iter()
                    .map(|byte| format!("{byte:02x}"))
                    .collect::<String>()
            };
            let mut exported = Map::new();
            exported.insert("tnf".to_owned(), json!(record.tnf));
            exported.insert("type".to_owned(), json!(hex(&record.kind)));
            if !record.id.is_empty() {
                exported.insert("id".to_owned(), json!(hex(&record.id)));
            }
            if !record.payload.is_empty() {
                exported.insert("payload".to_owned(), json!(hex(&record.payload)));
            }
            Value::Object(exported)
        })
        .collect()
}

/// What the reader reports.
#[derive(Debug, Clone, PartialEq)]
pub struct Detection {
    pub kind: u8,
    /// UID shown to the services (reversed for ST25TB).
    pub uid: Vec<u8>,
    pub removed: bool,
    pub flags: u8,
    pub data: Option<TagData>,
    pub info: Option<Map<String, Value>>,
}

/// Writes Nabaztag data (TagData::encode) on a tag; answers whether the
/// write succeeded. Dropping the answer channel abandons the request.
pub struct WriteRequest {
    pub kind: u8,
    pub id: Vec<u8>,
    pub data: Vec<u8>,
    pub done: oneshot::Sender<bool>,
}

enum Input {
    Message(u8, Vec<u8>),
    Write(WriteRequest),
    /// A pause of the discovery begins ([`Reader::pause`])…
    Pause,
    /// … or ends.
    Resume,
    Closed,
}

/// Handle to the reader.
#[derive(Clone)]
pub struct Reader {
    inputs: mpsc::Sender<Input>,
}

impl Reader {
    pub fn is_available() -> bool {
        std::path::Path::new(DEVICE).exists()
    }

    /// Opens the reader and starts discovering tags.
    pub fn start(events: UnboundedSender<Detection>) -> Result<Reader> {
        let device = OpenOptions::new()
            .read(true)
            .write(true)
            .open(DEVICE)
            .with_context(|| format!("opening {DEVICE}"))?;
        let mut input = device.try_clone()?;
        let (inputs, receiver) = mpsc::channel();
        let messages = inputs.clone();
        std::thread::Builder::new()
            .name("nfc-read".to_owned())
            .spawn(move || {
                loop {
                    match read_message(&mut input) {
                        Ok((kind, payload)) => {
                            if messages.send(Input::Message(kind, payload)).is_err() {
                                return;
                            }
                        }
                        Err(error) => {
                            tracing::error!(%error, "NFC reader");
                            let _ = messages.send(Input::Closed);
                            return;
                        }
                    }
                }
            })?;
        std::thread::Builder::new()
            .name("nfc".to_owned())
            .spawn(move || {
                let mut fsm = Fsm {
                    output: device,
                    inputs: receiver,
                    writes: VecDeque::new(),
                    paused: false,
                    idle: true,
                    events,
                };
                if let Err(error) = fsm.run() {
                    tracing::error!(%error, "NFC reader stopped");
                }
            })?;
        Ok(Reader { inputs })
    }

    pub fn write(&self, request: WriteRequest) {
        let _ = self.inputs.send(Input::Write(request));
    }

    /// Pauses the discovery (field off) until the [`Paused`] is dropped,
    /// whatever happens meanwhile. One pause at a time: nabd-rs takes one
    /// only from the idle state, which a take and a voice command leave for
    /// "recording" under the same lock.
    pub fn pause(&self) -> Paused {
        let _ = self.inputs.send(Input::Pause);
        Paused {
            inputs: self.inputs.clone(),
        }
    }
}

/// The discovery paused while this lives ([`Reader::pause`]).
#[must_use = "the NFC reader resumes as soon as this is dropped"]
pub struct Paused {
    inputs: mpsc::Sender<Input>,
}

impl Drop for Paused {
    fn drop(&mut self) {
        let _ = self.inputs.send(Input::Resume);
    }
}

fn read_message(input: &mut impl Read) -> Result<(u8, Vec<u8>)> {
    let mut header = [0u8; 3];
    input.read_exact(&mut header)?;
    let mut payload = vec![0u8; usize::from(u16::from_le_bytes([header[1], header[2]]))];
    input.read_exact(&mut payload)?;
    Ok((header[0], payload))
}

/// Answer to a frame: received bytes (or bits), and data (with CRC).
struct Answer {
    count: u16,
    data: Vec<u8>,
}

struct Fsm {
    output: File,
    inputs: mpsc::Receiver<Input>,
    /// Write requests received while busy.
    writes: VecDeque<WriteRequest>,
    /// The discovery is paused ([`Reader::pause`]).
    paused: bool,
    /// The reader is idle (field off), as far as we know.
    idle: bool,
    events: UnboundedSender<Detection>,
}

impl Fsm {
    fn send(&mut self, kind: u8, payload: &[u8]) -> Result<()> {
        let mut message = vec![kind];
        message.extend_from_slice(&u16::try_from(payload.len())?.to_le_bytes());
        message.extend_from_slice(payload);
        self.output.write_all(&message)?;
        if kind != IDLE_MODE_REQUEST {
            self.idle = false;
        }
        Ok(())
    }

    /// Next device message within `timeout` (write requests are queued,
    /// pauses noted).
    fn message(&mut self, timeout: Duration) -> Result<Option<(u8, Vec<u8>)>> {
        let deadline = Instant::now() + timeout;
        loop {
            match self
                .inputs
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            {
                Ok(Input::Message(kind, payload)) => {
                    if kind == IDLE_MODE_ACKNOWLEDGE {
                        self.idle = true;
                    }
                    return Ok(Some((kind, payload)));
                }
                Ok(Input::Write(request)) => self.writes.push_back(request),
                Ok(Input::Pause) => self.paused = true,
                Ok(Input::Resume) => self.paused = false,
                Ok(Input::Closed) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                    bail!("device closed")
                }
                Err(mpsc::RecvTimeoutError::Timeout) => return Ok(None),
            }
        }
    }

    /// Waits, idle, for the end of the pause of the discovery.
    fn wait_resumed(&mut self) -> Result<()> {
        self.go_idle()?;
        while self.paused {
            // The device says nothing while idle: only the inputs count.
            self.message(TICK)?;
        }
        Ok(())
    }

    /// Field off. An idle reader does not acknowledge: wait a little only.
    fn go_idle(&mut self) -> Result<()> {
        if self.idle {
            return Ok(());
        }
        self.send(IDLE_MODE_REQUEST, &[])?;
        let deadline = Instant::now() + ANSWER_TIMEOUT;
        while Instant::now() < deadline {
            if let Some((IDLE_MODE_ACKNOWLEDGE, _)) =
                self.message(deadline.saturating_duration_since(Instant::now()))?
            {
                return Ok(());
            }
        }
        tracing::warn!("NFC reader: no acknowledgement of the idle request");
        self.idle = true;
        Ok(())
    }

    fn discover(&mut self, protocols: u64, flags: u8) -> Result<()> {
        let mut payload = protocols.to_le_bytes().to_vec();
        payload.extend_from_slice(&0u32.to_le_bytes()); // polling period
        payload.extend_from_slice(&[0, 0, flags]); // device count, bitrate, flags
        self.send(DISCOVER_MODE_REQUEST, &payload)
    }

    /// Sends a frame to the selected tag; None if it failed.
    fn transceive(&mut self, frame: &[u8], rx_timeout: u16, flags: u8) -> Result<Option<Answer>> {
        let bits = if flags & BITS != 0 { 8 } else { 1 };
        let mut payload = u16::try_from(frame.len() * bits)?.to_le_bytes().to_vec();
        payload.extend_from_slice(&rx_timeout.to_le_bytes());
        payload.push(flags);
        payload.extend_from_slice(frame);
        self.send(TRANSCEIVE_FRAME_REQUEST, &payload)?;
        let deadline = Instant::now() + ANSWER_TIMEOUT;
        while Instant::now() < deadline {
            let Some((kind, payload)) =
                self.message(deadline.saturating_duration_since(Instant::now()))?
            else {
                break;
            };
            if kind != TRANSCEIVE_FRAME_RESPONSE {
                tracing::debug!(kind, "NFC: unexpected message");
                continue;
            }
            if payload.len() < 3 || payload[2] & ERROR != 0 {
                return Ok(None);
            }
            return Ok(Some(Answer {
                count: u16::from_le_bytes([payload[0], payload[1]]),
                data: payload[3..].to_vec(),
            }));
        }
        Ok(None)
    }

    fn report(
        &self,
        tag: &Tag,
        removed: bool,
        flags: u8,
        data: Option<TagData>,
        info: Option<Map<String, Value>>,
    ) {
        let detection = Detection {
            kind: tag.kind,
            uid: uid(tag.kind, &tag.id),
            removed,
            flags,
            data,
            info,
        };
        let _ = self.events.send(detection);
    }

    fn run(&mut self) -> Result<()> {
        loop {
            self.go_idle()?;
            if self.paused {
                self.wait_resumed()?;
                continue;
            }
            if let Some(request) = self.writes.pop_front() {
                if let Some(tag) = self.write(request)? {
                    self.wait_removal(&tag)?;
                }
                continue;
            }
            self.discover(ALL_PROTOCOLS, DISCOVER_SELECT)?;
            let tag = loop {
                if !self.writes.is_empty() || self.paused {
                    break None;
                }
                if let Some((SELECTED_TAG, payload)) = self.message(TICK)? {
                    match parse_tag(&payload) {
                        Ok(tag) => break Some(tag),
                        Err(error) => {
                            // The reader stopped on it: idle, then discover again.
                            tracing::warn!(%error, "NFC: unreadable tag");
                            break None;
                        }
                    }
                }
            };
            if let Some(tag) = tag {
                self.read(&tag)?;
                self.wait_removal(&tag)?;
            }
        }
    }

    /// Reads a selected tag and reports it.
    fn read(&mut self, tag: &Tag) -> Result<()> {
        let info = Some(tag.info.clone()).filter(|info| !info.is_empty());
        match tag.kind {
            TYPE_ST25TB => {
                let model = st25tb_model(&tag.id);
                let info = model.map(|model| Map::from_iter([("model".to_owned(), json!(model))]));
                match model {
                    Some(_) => match self.read_st25tb()? {
                        Some(data) => {
                            let (data, flags) = decode_st25tb(&data);
                            self.report(tag, false, flags, data, info);
                        }
                        None => self.report(tag, false, UNKNOWN_PICC, None, info),
                    },
                    None => self.report(tag, false, UNKNOWN_PICC, None, info),
                }
            }
            TYPE_T2T => match self.read_t2t()? {
                Some((area, locked)) => {
                    let messages = ndef::messages(&area);
                    let (data, flags) = decode_t2t(&messages, locked);
                    let mut info = tag.info.clone();
                    let records = exported_records(&messages);
                    if !records.is_empty() {
                        info.insert("ndef".to_owned(), Value::Array(records));
                    }
                    self.report(tag, false, flags, data, Some(info));
                }
                None => {
                    tracing::info!("NFC: could not read NDEF (not a formatted T2T?)");
                    self.report(tag, false, UNKNOWN_PICC, None, info);
                }
            },
            _ => {
                tracing::info!(kind = tag.kind, "NFC: unsupported tag");
                self.report(tag, false, UNKNOWN_PICC, None, info);
            }
        }
        self.go_idle()
    }

    /// Reports the removal of the tag (or stops for a write request). A
    /// pause meanwhile: the field off until its end, then the tag is looked
    /// for again (never reported as a new one).
    fn wait_removal(&mut self, tag: &Tag) -> Result<()> {
        self.go_idle()?;
        self.discover(protocol_mask(tag.kind), 0)?;
        let mut deadline = Instant::now() + REMOVED_TIMEOUT;
        loop {
            if self.paused {
                self.wait_resumed()?;
                self.discover(protocol_mask(tag.kind), 0)?;
                deadline = Instant::now() + REMOVED_TIMEOUT;
                continue;
            }
            if !self.writes.is_empty() {
                // Written, then its removal waited for again (run).
                return Ok(());
            }
            let now = Instant::now();
            if now >= deadline {
                break;
            }
            if let Some((DETECTED_TAG, payload)) = self.message(TICK.min(deadline - now))? {
                if parse_tag(&payload).is_ok_and(|seen| seen.id == tag.id) {
                    deadline = Instant::now() + REMOVED_TIMEOUT;
                } else {
                    break; // another tag: this one is gone
                }
            }
        }
        self.report(tag, true, 0, None, None);
        Ok(())
    }

    /// ST25TB: user blocks 7-15 and the system block 255 (40 bytes).
    fn read_st25tb(&mut self) -> Result<Option<Vec<u8>>> {
        let mut data = Vec::new();
        for block in (7..16).chain(std::iter::once(255u8)) {
            match self.transceive(&[0x08, block], 302, 0)? {
                Some(answer) if answer.count == 6 && answer.data.len() >= 4 => {
                    data.extend_from_slice(&answer.data[..4])
                }
                _ => return Ok(None),
            }
        }
        Ok(Some(data))
    }

    /// T2T: blocks from `start` (four per READ), within sector 0.
    fn read_t2t_blocks(&mut self, start: u8, count: usize) -> Result<Option<Vec<u8>>> {
        let mut data = Vec::new();
        let mut block = usize::from(start);
        let mut left = count;
        while left > 0 {
            let Ok(number) = u8::try_from(block) else {
                return Ok(None);
            }; // other sectors: unsupported
            match self.transceive(&[0x30, number], 25_000, 0)? {
                Some(answer) if answer.count == 18 && answer.data.len() >= 16 => {
                    let keep = left.min(4);
                    data.extend_from_slice(&answer.data[..4 * keep]);
                    block += keep;
                    left -= keep;
                }
                _ => return Ok(None),
            }
        }
        Ok(Some(data))
    }

    /// T2T: data area (from block 4) and lock state, per the capability
    /// container (block 3); None if not an NDEF tag.
    fn read_t2t(&mut self) -> Result<Option<(Vec<u8>, bool)>> {
        let Some(first) = self.read_t2t_blocks(3, 4)? else {
            return Ok(None);
        };
        let (cc, start) = first.split_at(4);
        if cc[0] != 0xE1 || cc[1] != 0x10 || !matches!(cc[3], 0x00 | 0x0F) {
            return Ok(None);
        }
        let size = usize::from(cc[2]) * 8;
        let mut area = start.to_vec();
        if size > area.len() {
            let Some(rest) = self.read_t2t_blocks(7, (size - area.len()) / 4)? else {
                return Ok(None);
            };
            area.extend(rest);
        }
        area.truncate(size);
        Ok(Some((area, cc[3] == 0x0F)))
    }

    /// Selects the tag of a write request, writes, answers. Only the
    /// errors of the device are returned: a bad request or tag answers false.
    /// Writes a tag; the tag if it was written (it is still on the nose).
    fn write(&mut self, request: WriteRequest) -> Result<Option<Tag>> {
        if !valid_uid_length(request.kind, request.id.len()) {
            tracing::error!(
                kind = request.kind,
                length = request.id.len(),
                "NFC: invalid UID to write"
            );
            let _ = request.done.send(false);
            return Ok(None);
        }
        let mut payload = vec![request.kind];
        if is_iso14443a(request.kind) {
            // 4, 7 or 10 bytes.
            payload.extend(u8::try_from(request.id.len()));
        }
        payload.extend_from_slice(&request.id);
        self.send(SELECT_TAG, &payload)?;
        let selected = loop {
            if request.done.is_closed() {
                tracing::info!("NFC: write abandoned (tag not found in time)");
                return Ok(None);
            }
            match self.message(TICK)? {
                Some((SELECTED_TAG, payload)) => match parse_tag(&payload) {
                    Ok(tag) => break tag,
                    Err(error) => {
                        tracing::warn!(%error, "NFC: unreadable tag to write");
                        let _ = request.done.send(false);
                        return Ok(None);
                    }
                },
                Some((kind, _)) => tracing::debug!(kind, "NFC: unexpected message while selecting"),
                None => {}
            }
        };
        let written = match selected.kind {
            TYPE_ST25TB => self.write_st25tb(&request.data)?,
            TYPE_T2T => self.write_t2t(&request.data)?,
            kind => {
                tracing::error!(kind, "NFC: cannot write this tag type");
                false
            }
        };
        let _ = request.done.send(written);
        Ok(written.then_some(selected))
    }

    /// ST25TB: blocks from 7 (each write is unanswered), then a read of the
    /// system block to check the tag is still there.
    fn write_st25tb(&mut self, data: &[u8]) -> Result<bool> {
        if data.len() > 36 || !data.len().is_multiple_of(4) {
            tracing::error!(length = data.len(), "NFC: too much data for a ST25TB tag");
            return Ok(false);
        }
        for (block, bytes) in (7u8..).zip(data.chunks(4)) {
            let mut frame = vec![0x09, block];
            frame.extend_from_slice(bytes);
            match self.transceive(&frame, 7000, TX_ONLY)? {
                Some(answer) if answer.count == 0 => {}
                _ => return Ok(false),
            }
        }
        Ok(self
            .transceive(&[0x08, 255], 302, 0)?
            .is_some_and(|answer| answer.count == 6))
    }

    /// T2T: the NDEF message with the Nabaztag record, written over the
    /// blocks that change.
    fn write_t2t(&mut self, data: &[u8]) -> Result<bool> {
        let Some(first) = self.read_t2t_blocks(3, 4)? else {
            return Ok(false);
        };
        let (cc, start) = first.split_at(4);
        if cc[0] != 0xE1 || cc[1] != 0x10 || cc[3] != 0x00 {
            tracing::error!("NFC: tag not NDEF-formatted or locked");
            return Ok(false);
        }
        let size = usize::from(cc[2]) * 8;
        let mut area = start.to_vec();
        if size > area.len() {
            let Some(rest) = self.read_t2t_blocks(7, (size - area.len()) / 4)? else {
                return Ok(false);
            };
            area.extend(rest);
        }
        area.truncate(size);
        let record = Record {
            tnf: ndef::TNF_EXTERNAL,
            kind: ndef::NABAZTAG_TYPE.to_vec(),
            id: Vec::new(),
            payload: data.to_vec(),
        };
        let Some(new) = ndef::replace_message(&area, &ndef::encode_record(&record)) else {
            tracing::error!("NFC: no room on the tag");
            return Ok(false);
        };
        let Some((first_block, bytes)) = ndef::changed_blocks(&area, &new, 4) else {
            return Ok(true);
        };
        for (block, chunk) in (first_block..).zip(bytes.chunks(4)) {
            let mut frame = vec![0xA2, block];
            frame.extend_from_slice(chunk);
            match self.transceive(&frame, 30_000, BITS | NOCRC_RX | NOPAR_RX)? {
                Some(answer)
                    if answer.count == 4
                        && answer.data.first().is_some_and(|ack| ack & 0x0F == 0x0A) => {}
                _ => return Ok(false),
            }
        }
        Ok(true)
    }
}

/// Hardware test: shows the tags put on the nose (and removed) for 30 s.
pub async fn test() -> Result<()> {
    let (events, mut detections) = tokio::sync::mpsc::unbounded_channel();
    let _reader = Reader::start(events)?;
    println!("pose un tag sur le nez du lapin, puis retire-le (30 s)…");
    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
    while let Ok(Some(detection)) = tokio::time::timeout_at(deadline, detections.recv()).await {
        let what = if detection.removed {
            "retiré"
        } else {
            "détecté"
        };
        println!(
            "{what} : {} uid {} (drapeaux {})",
            technology_name(detection.kind),
            format_uid(&detection.uid),
            detection.flags
        );
        if let Some(data) = detection.data {
            println!(
                "  nabaztag : application {}, image {}, données {:?}",
                data.app,
                data.picture,
                data.text()
            );
        }
        if let Some(info) = detection.info {
            println!("  infos : {}", Value::Object(info));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::fd::OwnedFd;
    use std::os::unix::net::UnixStream;

    /// A reader on a socket pair: the test plays the device.
    struct Device {
        inputs: mpsc::Sender<Input>,
        socket: UnixStream,
        fsm: std::thread::JoinHandle<Result<()>>,
        /// What the reader reports to the services.
        events: tokio::sync::mpsc::UnboundedReceiver<Detection>,
    }

    impl Device {
        fn start() -> Result<Device> {
            let (ours, socket) = UnixStream::pair()?;
            socket.set_read_timeout(Some(Duration::from_secs(5)))?;
            let (inputs, receiver) = mpsc::channel();
            let (events, reported) = tokio::sync::mpsc::unbounded_channel();
            let mut fsm = Fsm {
                output: File::from(OwnedFd::from(ours)),
                inputs: receiver,
                writes: VecDeque::new(),
                paused: false,
                idle: true,
                events,
            };
            let fsm = std::thread::spawn(move || fsm.run());
            Ok(Device {
                inputs,
                socket,
                fsm,
                events: reported,
            })
        }

        /// Type of the next message sent to the device.
        fn request(&mut self) -> Result<u8> {
            Ok(read_message(&mut self.socket)?.0)
        }

        /// The next message sent to the device, with its payload.
        fn request_with_payload(&mut self) -> Result<(u8, Vec<u8>)> {
            read_message(&mut self.socket)
        }

        fn answer(&self, kind: u8, payload: &[u8]) -> Result<()> {
            Ok(self.inputs.send(Input::Message(kind, payload.to_vec()))?)
        }

        /// Sends a write request (during discovery): the reader goes idle.
        fn write(&mut self, kind: u8, id: Vec<u8>) -> Result<oneshot::Receiver<bool>> {
            let (done, written) = oneshot::channel();
            let request = WriteRequest {
                kind,
                id,
                data: TagData::encode(0, 12, None),
                done,
            };
            self.inputs.send(Input::Write(request))?;
            assert_eq!(self.request()?, IDLE_MODE_REQUEST);
            self.answer(IDLE_MODE_ACKNOWLEDGE, &[])?;
            Ok(written)
        }

        /// The reader handle of this device (its pause).
        fn reader(&self) -> Reader {
            Reader {
                inputs: self.inputs.clone(),
            }
        }

        /// Nothing is sent to the device for `during`.
        fn silent(&mut self, during: Duration) -> Result<bool> {
            self.socket.set_read_timeout(Some(during))?;
            let mut byte = [0u8; 1];
            let silent = match self.socket.read(&mut byte) {
                Err(error) => matches!(
                    error.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ),
                Ok(_) => false,
            };
            self.socket.set_read_timeout(Some(Duration::from_secs(5)))?;
            Ok(silent)
        }

        /// The device goes away: the reader stops with an error.
        fn close(self) -> bool {
            let _ = self.inputs.send(Input::Closed);
            self.fsm.join().is_ok_and(|result| result.is_err())
        }
    }

    #[test]
    fn uid_trop_long_ne_tue_pas_le_lecteur_nfc() -> Result<()> {
        let mut device = Device::start()?;
        assert_eq!(device.request()?, DISCOVER_MODE_REQUEST);
        let written = device.write(TYPE_T2T, vec![4; 300])?;
        assert_eq!(written.blocking_recv(), Ok(false));
        assert_eq!(device.request()?, DISCOVER_MODE_REQUEST);
        assert!(device.close());
        Ok(())
    }

    #[test]
    fn tag_illisible_a_l_ecriture_repond_non() -> Result<()> {
        let mut device = Device::start()?;
        assert_eq!(device.request()?, DISCOVER_MODE_REQUEST);
        let written = device.write(TYPE_T2T, vec![4, 1, 2, 3, 4, 5, 6])?;
        assert_eq!(device.request()?, SELECT_TAG);
        device.answer(SELECTED_TAG, &[2, 0x44])?;
        assert_eq!(written.blocking_recv(), Ok(false));
        assert_eq!(device.request()?, IDLE_MODE_REQUEST);
        device.answer(IDLE_MODE_ACKNOWLEDGE, &[])?;
        assert_eq!(device.request()?, DISCOVER_MODE_REQUEST);
        assert!(device.close());
        Ok(())
    }

    /// pynab #389: a written tag is not reported as a new tag (the sleep
    /// tag put the rabbit to sleep while it was written); the reader waits
    /// for its removal, as after a read.
    #[test]
    fn tag_ecrit_n_est_pas_redecouvert() -> Result<()> {
        let st25tb = [17, 1, 2, 3, 4, 5, 0x1B, 2, 0xD0];
        let mut device = Device::start()?;
        assert_eq!(device.request()?, DISCOVER_MODE_REQUEST);
        let written = device.write(TYPE_ST25TB, st25tb[1..].to_vec())?;
        assert_eq!(device.request()?, SELECT_TAG);
        device.answer(SELECTED_TAG, &st25tb)?;
        // Blocks written (unanswered frames), then the system block read.
        loop {
            let (kind, payload) = device.request_with_payload()?;
            assert_eq!(kind, TRANSCEIVE_FRAME_REQUEST);
            match payload.get(5) {
                Some(0x09) => device.answer(TRANSCEIVE_FRAME_RESPONSE, &[0, 0, 0])?,
                Some(0x08) => {
                    device.answer(
                        TRANSCEIVE_FRAME_RESPONSE,
                        &[6, 0, 0, 0xFF, 0xFF, 0xFF, 0xFF],
                    )?;
                    break;
                }
                other => anyhow::bail!("unexpected frame {other:?}"),
            }
        }
        assert_eq!(written.blocking_recv(), Ok(true));
        assert_eq!(device.request()?, IDLE_MODE_REQUEST);
        device.answer(IDLE_MODE_ACKNOWLEDGE, &[])?;
        // Removal detection: its protocol only, without selecting.
        let (kind, payload) = device.request_with_payload()?;
        assert_eq!(kind, DISCOVER_MODE_REQUEST);
        assert_eq!(payload.last(), Some(&0));
        assert_eq!(
            payload.get(..8),
            Some(&protocol_mask(TYPE_ST25TB).to_le_bytes()[..])
        );
        // Lifted: only its removal is reported.
        let removed = device.events.blocking_recv();
        assert_eq!(removed.as_ref().map(|d| d.removed), Some(true));
        assert!(device.events.try_recv().is_err());
        assert!(device.close());
        Ok(())
    }

    /// pynab #413: the field off while the microphone records, the
    /// discovery again after.
    #[test]
    fn pause_coupe_la_decouverte_jusqu_a_la_reprise() -> Result<()> {
        let mut device = Device::start()?;
        assert_eq!(device.request()?, DISCOVER_MODE_REQUEST);
        let paused = device.reader().pause();
        assert_eq!(device.request()?, IDLE_MODE_REQUEST);
        device.answer(IDLE_MODE_ACKNOWLEDGE, &[])?;
        assert!(device.silent(TICK * 3)?, "no discovery while paused");
        drop(paused);
        let (kind, payload) = device.request_with_payload()?;
        assert_eq!(kind, DISCOVER_MODE_REQUEST);
        assert_eq!(payload.get(..8), Some(&ALL_PROTOCOLS.to_le_bytes()[..]));
        assert!(device.close());
        Ok(())
    }

    /// A tag on the nose when the pause begins: the field off, then only
    /// its removal looked for (its protocol, without selecting), never a
    /// new detection that would run its action again.
    #[test]
    fn pause_pendant_un_tag_pose() -> Result<()> {
        let mut device = Device::start()?;
        assert_eq!(device.request()?, DISCOVER_MODE_REQUEST);
        // A tag of an unknown model: reported at once, without reading it.
        device.answer(SELECTED_TAG, &[17, 1, 2, 3, 4, 5, 0x00, 0, 0xD0])?;
        assert_eq!(device.request()?, IDLE_MODE_REQUEST);
        device.answer(IDLE_MODE_ACKNOWLEDGE, &[])?;
        let detected = device.events.blocking_recv();
        assert_eq!(detected.as_ref().map(|d| d.removed), Some(false));
        assert_eq!(device.request()?, DISCOVER_MODE_REQUEST);
        let paused = device.reader().pause();
        assert_eq!(device.request()?, IDLE_MODE_REQUEST);
        device.answer(IDLE_MODE_ACKNOWLEDGE, &[])?;
        assert!(device.silent(REMOVED_TIMEOUT + TICK)?);
        drop(paused);
        let (kind, payload) = device.request_with_payload()?;
        assert_eq!(kind, DISCOVER_MODE_REQUEST);
        assert_eq!(payload.last(), Some(&0), "without selecting");
        assert_eq!(
            payload.get(..8),
            Some(&protocol_mask(TYPE_ST25TB).to_le_bytes()[..])
        );
        // Then lifted: its removal only.
        let removed = device.events.blocking_recv();
        assert_eq!(removed.as_ref().map(|d| d.removed), Some(true));
        assert!(device.events.try_recv().is_err());
        assert!(device.close());
        Ok(())
    }

    /// A write request during a pause waits for its end.
    #[test]
    fn ecriture_attend_la_fin_de_la_pause() -> Result<()> {
        let mut device = Device::start()?;
        assert_eq!(device.request()?, DISCOVER_MODE_REQUEST);
        let paused = device.reader().pause();
        assert_eq!(device.request()?, IDLE_MODE_REQUEST);
        device.answer(IDLE_MODE_ACKNOWLEDGE, &[])?;
        let (done, written) = oneshot::channel();
        device.inputs.send(Input::Write(WriteRequest {
            kind: TYPE_T2T,
            id: vec![4, 1, 2, 3, 4, 5, 6],
            data: TagData::encode(0, 12, None),
            done,
        }))?;
        assert!(device.silent(TICK * 3)?, "no write while paused");
        drop(paused);
        assert_eq!(device.request()?, SELECT_TAG);
        device.answer(SELECTED_TAG, &[2, 0x44])?;
        assert_eq!(written.blocking_recv(), Ok(false));
        assert!(device.close());
        Ok(())
    }

    #[test]
    fn tag_illisible_relance_la_decouverte() -> Result<()> {
        let mut device = Device::start()?;
        assert_eq!(device.request()?, DISCOVER_MODE_REQUEST);
        device.answer(SELECTED_TAG, &[])?;
        assert_eq!(device.request()?, IDLE_MODE_REQUEST);
        device.answer(IDLE_MODE_ACKNOWLEDGE, &[])?;
        assert_eq!(device.request()?, DISCOVER_MODE_REQUEST);
        assert!(device.close());
        Ok(())
    }

    #[test]
    fn protocol_masks() {
        assert_eq!(protocol_mask(TYPE_T2T), 1 << 2);
        assert_eq!(protocol_mask(TYPE_ST25TB), 1 << 17);
        assert_eq!(protocol_mask(64), ALL_PROTOCOLS);
        assert_eq!(protocol_mask(255), ALL_PROTOCOLS);
    }

    #[test]
    fn uid_lengths() {
        assert!(valid_uid_length(TYPE_T2T, 7));
        assert!(valid_uid_length(1, 4));
        assert!(valid_uid_length(6, 10));
        assert!(!valid_uid_length(TYPE_T2T, 8));
        assert!(valid_uid_length(TYPE_ST25TB, 8));
        assert!(!valid_uid_length(TYPE_ST25TB, 7));
        assert!(valid_uid_length(TYPE_ISO14443B, 4));
        assert!(!valid_uid_length(24, 4));
    }

    #[test]
    fn st25tb_nabaztag_data() {
        let mut data = vec![7, 3, b'b', b'N', b'1', 0xFF, 0xFF, 0xFF];
        data.resize(36, 0xFF);
        data.extend_from_slice(&[0xFF, 0xFF, 0xFF, 0xFF]); // system block: unlocked
        let (decoded, flags) = decode_st25tb(&data);
        assert_eq!(flags, FORMATTED);
        assert_eq!(
            decoded.map(|d| (d.app, d.picture, d.text())),
            Some((7, 3, "1".to_owned()))
        );
        let mut blank = vec![0xFF; 36];
        blank.extend_from_slice(&[0, 0, 0, 0]); // locked
        assert_eq!(decode_st25tb(&blank), (None, CLEAR | READONLY));
        blank[5] = 0x42;
        assert_eq!(decode_st25tb(&blank).1, FOREIGN_DATA | READONLY);
    }

    #[test]
    fn tags() {
        let st25tb = parse_tag(&[17, 1, 2, 3, 4, 5, 0x1B, 2, 0xD0]).ok();
        assert_eq!(
            st25tb
                .as_ref()
                .map(|t| format_uid(&uid(t.kind, &t.id)))
                .as_deref(),
            Some("d0:02:1b:05:04:03:02:01")
        );
        assert_eq!(st25tb.map(|t| st25tb_model(&t.id)), Some(Some("SRI512")));
        let ntag = parse_tag(&[2, 0x44, 0, 0, 7, 4, 1, 2, 3, 4, 5, 6]).ok();
        assert_eq!(
            ntag.as_ref().map(|tag| tag.id.clone()),
            Some(vec![4, 1, 2, 3, 4, 5, 6])
        );
        assert_eq!(
            ntag.map(|tag| tag.info.get("sak").cloned()),
            Some(Some(json!(0)))
        );
        assert!(parse_tag(&[2, 0x44]).is_err());
    }

    #[test]
    fn technologies() {
        assert_eq!(technology_kind("ST25TB"), Some(17));
        assert_eq!(technology_kind("iso14443a_t2t"), Some(2));
        assert_eq!(technology_kind("nfcf"), None);
        assert_eq!(technology_name(24), "unknown");
    }

    #[test]
    fn t2t_support() {
        let nabaztag = Record {
            tnf: ndef::TNF_EXTERNAL,
            kind: ndef::NABAZTAG_TYPE.to_vec(),
            id: Vec::new(),
            payload: TagData::encode(1, 12, Some(b"x")),
        };
        let uri = Record {
            tnf: 1,
            kind: b"U".to_vec(),
            id: Vec::new(),
            payload: b"\x04example.org".to_vec(),
        };
        assert_eq!(decode_t2t(&[None], false), (None, CLEAR));
        assert_eq!(decode_t2t(&[], true), (None, CLEAR | READONLY));
        assert_eq!(
            decode_t2t(&[Some(vec![uri.clone()])], false).1,
            FOREIGN_DATA
        );
        let (data, flags) = decode_t2t(&[Some(vec![uri, nabaztag])], false);
        assert_eq!(flags, FORMATTED);
        assert_eq!(data.map(|d| d.app), Some(12));
    }
}
