//! RFID reader of the 2019 cards ([`super::RFID_DEVICE`], cr14 driver),
//! and the reading/writing of the Nabaztag tags on it (pynab:
//! nabd/rfid_dev.py).
//!
//! The CR14 reads the ST25TB/SRI tags only (the ztamps of the Nabaztag):
//! 8-byte UIDs, no NDEF. The driver, opened read-write, waits for commands
//! (one byte, then their arguments) and answers with messages (a header
//! byte, then their payload); UIDs and blocks travel little-endian, as the
//! tag sends them, like the ST25TB identifiers of the NFC reader. Each
//! command replaces the previous one:
//!
//! - `p` (poll once): polls every 0.5 s until a tag answers, sends
//!   `u` + UID (8 bytes), then goes idle;
//! - `P` (poll repeat): every 0.5 s, `u` + UID for each tag in the field;
//! - `i`: idle (the field is off between polls anyway);
//! - `R` + UID + count + addresses: once that tag answers, `R` + count +
//!   the blocks (4 bytes each), then idle;
//! - `W` + UID + count + addresses + blocks: once that tag answers, writes
//!   the blocks, reads them back and sends `R`'s answer under `W`, then
//!   idle. The driver refuses the system block (255, one-time programmable)
//!   and blocks 0 to 6 (OTP area, counters) unless its
//!   `allow_otp_area_writes` parameter is set: write() fails with EPERM
//!   (EINVAL: unknown header, ERANGE: no block), the write is answered
//!   "not written" and the reader goes on. Nabaztag data go to blocks 7 to
//!   15 ([`st25tb::FIRST_DATA_BLOCK`]).
//!
//! The answers carry no UID: a command given up is replaced by `i`, and
//! what the driver sent meanwhile is dropped, so that a late answer is not
//! taken for the next command's.
//!
//! The procedure is that of the NFC reader ([`super::Fsm`]):
//!
//!   poll once --u--> read the blocks, report "detected"
//!     ^                  |                     |
//!     |                  | not read in time    v
//!     +--- report "removed" <------------ 2 s without its UID (poll repeat)
//!
//! A tag not read in time (taken off at once) is only reported removed, as
//! pynab does. A write request interrupts the discovery or the removal
//! detection, a written tag is followed until its removal (pynab #389), a
//! pause puts the driver idle until its end (pynab #413), a read or a write
//! included: the read is given up (the tag is discovered again after the
//! pause), the write sent again. Another tag seen while waiting for a
//! removal neither means that the tag left nor keeps it: the CR14 sees
//! several tags at once (anticollision); it is discovered once the first
//! one is removed.

use std::fs::File;
use std::io::{self, Read, Write};
use std::time::{Duration, Instant};

use anyhow::Result;
use rustix::io::Errno;
use serde_json::Map;
use tokio::sync::mpsc::UnboundedSender;

use super::{
    ANSWER_TIMEOUT, Detection, Inbox, TICK, TYPE_ST25TB, Tag, UNKNOWN_PICC, WriteRequest, detected,
    removed, st25tb, st25tb_detection, st25tb_model,
};

// Commands (client => driver).
const POLL_ONCE: u8 = b'p';
const POLL_REPEAT: u8 = b'P';
const IDLE: u8 = b'i';
// Messages (driver => client); the block ones are also commands.
const UID: u8 = b'u';
const READ_SINGLE_BLOCK: u8 = b'r';
const WRITE_SINGLE_BLOCK: u8 = b'w';
const READ_MULTIPLE_BLOCKS: u8 = b'R';
const WRITE_MULTIPLE_BLOCKS: u8 = b'W';

const UID_LENGTH: usize = 8;
/// A tag not seen for this long is removed. The driver polls every 0.51 s
/// and a tag may miss a poll or two (three are 1.53 s).
const REMOVED_TIMEOUT: Duration = Duration::from_secs(2);

/// A message of the driver: its header and its payload.
type Message = (u8, Vec<u8>);

/// Next message of the driver: its header and its payload (the UID, or the
/// blocks without their count). A byte that is not a header is skipped:
/// the next one is read as a header. Errors: the device closed or gone, or
/// a message cut short.
pub(super) fn read_message(input: &mut impl Read) -> Result<Message> {
    let mut byte = [0u8; 1];
    loop {
        input.read_exact(&mut byte)?;
        let header = byte[0];
        let length = match header {
            UID => UID_LENGTH,
            READ_SINGLE_BLOCK | WRITE_SINGLE_BLOCK => st25tb::BLOCK_LENGTH,
            READ_MULTIPLE_BLOCKS | WRITE_MULTIPLE_BLOCKS => {
                input.read_exact(&mut byte)?;
                usize::from(byte[0]) * st25tb::BLOCK_LENGTH
            }
            _ => {
                tracing::warn!(header, "RFID: unknown message header, skipped");
                continue;
            }
        };
        let mut payload = vec![0u8; length];
        input.read_exact(&mut payload)?;
        return Ok((header, payload));
    }
}

/// The `R` command of the [`st25tb::BLOCKS_TO_READ`] of a tag.
fn read_command(id: &[u8]) -> Vec<u8> {
    let mut command = vec![READ_MULTIPLE_BLOCKS];
    command.extend_from_slice(id);
    command.push(st25tb::READ_COUNT);
    command.extend_from_slice(&st25tb::BLOCKS_TO_READ);
    command
}

/// The `W` command writing Nabaztag data (TagData::encode) from the first
/// data block; None if the data does not fit ([`st25tb::fits`]).
fn write_command(id: &[u8], data: &[u8]) -> Option<Vec<u8>> {
    if !st25tb::fits(data) {
        return None;
    }
    let count = u8::try_from(data.len() / st25tb::BLOCK_LENGTH).ok()?;
    let mut command = vec![WRITE_MULTIPLE_BLOCKS];
    command.extend_from_slice(id);
    command.push(count);
    command.extend(st25tb::FIRST_DATA_BLOCK..st25tb::FIRST_DATA_BLOCK + count);
    command.extend_from_slice(data);
    Some(command)
}

/// A tag as the driver gives it (UID little-endian, as the NFC reader's
/// ST25TB identifiers).
fn tag(id: Vec<u8>) -> Tag {
    Tag {
        kind: TYPE_ST25TB,
        id,
        info: Map::new(),
    }
}

/// Whether the driver refused a command (it is dropped, the device goes
/// on): a protected block (EPERM), an unknown header (EINVAL), a `W` or `R`
/// with no block (ERANGE). The other errors are those of the device.
fn refused(error: &io::Error) -> bool {
    matches!(
        Errno::from_io_error(error),
        Some(Errno::PERM | Errno::INVAL | Errno::RANGE)
    )
}

/// The reader's state machine; `output` is the device (a stand-in in the
/// tests).
pub(super) struct Fsm<O = File> {
    pub(super) output: O,
    pub(super) inbox: Inbox,
    pub(super) events: UnboundedSender<Detection>,
}

impl<O: Write> Fsm<O> {
    fn send(&mut self, command: &[u8]) -> io::Result<()> {
        self.output.write_all(command)
    }

    fn report(&self, detection: Detection) {
        let _ = self.events.send(detection);
    }

    /// Waits, idle, for the end of the pause of the discovery.
    fn wait_resumed(&mut self) -> Result<()> {
        self.send(&[IDLE])?;
        while self.inbox.paused {
            // A late UID or answer is dropped: only the inputs count.
            self.inbox.message(TICK)?;
        }
        Ok(())
    }

    /// Gives up the command under way: idle, and what the driver sent
    /// meanwhile dropped (it says nothing while idle).
    fn cancel(&mut self) -> Result<()> {
        self.send(&[IDLE])?;
        while self.inbox.message(TICK)?.is_some() {}
        Ok(())
    }

    pub(super) fn run(&mut self) -> Result<()> {
        loop {
            if self.inbox.paused {
                self.wait_resumed()?;
                continue;
            }
            if let Some(request) = self.inbox.writes.pop_front() {
                if let Some(tag) = self.write(request)? {
                    self.wait_removal(&tag)?;
                }
                continue;
            }
            self.send(&[POLL_ONCE])?;
            let tag = loop {
                if !self.inbox.writes.is_empty() || self.inbox.paused {
                    break None;
                }
                if let Some((UID, id)) = self.inbox.message(TICK)? {
                    break Some(tag(id));
                }
            };
            if let Some(tag) = tag
                && self.read(&tag)?
            {
                self.wait_removal(&tag)?;
            }
        }
    }

    /// Reads a tag just discovered and reports it; false if it was not
    /// reported "detected": taken off before it was read (reported
    /// removed only, as pynab does), or a pause began (nothing reported,
    /// the tag is discovered again after the pause).
    fn read(&mut self, tag: &Tag) -> Result<bool> {
        let Some(model) = st25tb_model(&tag.id) else {
            self.report(detected(tag, UNKNOWN_PICC, None, None));
            return Ok(true);
        };
        self.send(&read_command(&tag.id))?;
        let deadline = Instant::now() + ANSWER_TIMEOUT;
        loop {
            if self.inbox.paused {
                tracing::info!(
                    "RFID: read interrupted by a pause, the tag is discovered again after it"
                );
                return Ok(false);
            }
            let now = Instant::now();
            if now >= deadline {
                tracing::info!("RFID: tag removed before it was read");
                self.cancel()?;
                self.report(removed(tag));
                return Ok(false);
            }
            // UIDs of the discovery may still come before the answer.
            if let Some((READ_MULTIPLE_BLOCKS, blocks)) =
                self.inbox.message(TICK.min(deadline - now))?
            {
                let expected = st25tb::BLOCKS_TO_READ.len() * st25tb::BLOCK_LENGTH;
                if blocks.len() != expected {
                    tracing::warn!(length = blocks.len(), "RFID: unexpected answer to a read");
                }
                let blocks = Some(blocks).filter(|blocks| blocks.len() == expected);
                self.report(st25tb_detection(tag, model, blocks.as_deref()));
                return Ok(true);
            }
        }
    }

    /// Reports the removal of the tag (or stops for a write request). A
    /// pause meanwhile: the driver idle until its end, then the tag is
    /// looked for again (never reported as a new one).
    fn wait_removal(&mut self, tag: &Tag) -> Result<()> {
        self.send(&[POLL_REPEAT])?;
        let mut deadline = Instant::now() + REMOVED_TIMEOUT;
        loop {
            if self.inbox.paused {
                self.wait_resumed()?;
                self.send(&[POLL_REPEAT])?;
                deadline = Instant::now() + REMOVED_TIMEOUT;
                continue;
            }
            if !self.inbox.writes.is_empty() {
                // Written, then its removal waited for again (run).
                return Ok(());
            }
            let now = Instant::now();
            if now >= deadline {
                break;
            }
            if let Some((UID, id)) = self.inbox.message(TICK.min(deadline - now))?
                && id == tag.id
            {
                deadline = Instant::now() + REMOVED_TIMEOUT;
            }
        }
        self.report(removed(tag));
        Ok(())
    }

    /// Writes a tag (once it answers), answers whether the blocks read back
    /// are those written; the tag if it was written (it is still on the
    /// nose). A pause meanwhile: the driver idle until its end, then the
    /// command sent again. A command the driver refuses ([`refused`]) is
    /// answered "not written", the reader goes on; only the other errors
    /// of the device are returned.
    fn write(&mut self, request: WriteRequest) -> Result<Option<Tag>> {
        if request.kind != TYPE_ST25TB || request.id.len() != UID_LENGTH {
            tracing::error!(
                kind = request.kind,
                length = request.id.len(),
                "RFID: the CR14 writes ST25TB tags only"
            );
            let _ = request.done.send(false);
            return Ok(None);
        }
        let Some(command) = write_command(&request.id, &request.data) else {
            tracing::error!(
                length = request.data.len(),
                "RFID: data do not fit an ST25TB tag"
            );
            let _ = request.done.send(false);
            return Ok(None);
        };
        let mut sent = false;
        loop {
            if request.done.is_closed() {
                tracing::info!("RFID: write abandoned (tag not found in time)");
                if sent {
                    // Else the driver would write it later, and its answer
                    // would be taken for the next write's.
                    self.cancel()?;
                }
                return Ok(None);
            }
            if self.inbox.paused {
                self.wait_resumed()?;
                sent = false;
                continue;
            }
            if !sent {
                match self.send(&command) {
                    Err(error) if refused(&error) => {
                        // The driver dropped it whole: it polls as before.
                        tracing::error!(%error, "RFID: the driver refused the write");
                        let _ = request.done.send(false);
                        return Ok(None);
                    }
                    result => result?,
                }
                sent = true;
            }
            if let Some((WRITE_MULTIPLE_BLOCKS, read_back)) = self.inbox.message(TICK)? {
                // Each block read back, as many as written.
                if read_back.len() != request.data.len() {
                    tracing::error!(
                        length = read_back.len(),
                        "RFID: unexpected answer to a write"
                    );
                    let _ = request.done.send(false);
                    return Ok(None);
                }
                let written = read_back == request.data;
                if !written {
                    tracing::error!("RFID: the blocks read back differ from those written");
                }
                let _ = request.done.send(written);
                return Ok(written.then(|| tag(request.id)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{FORMATTED, Input, Reader, TYPE_T2T, uid};
    use super::*;
    use crate::ndef::TagData;
    use anyhow::Context;
    use std::os::fd::OwnedFd;
    use std::os::unix::net::UnixStream;
    use std::sync::mpsc;
    use tokio::sync::oneshot;

    /// UID of a SRI512 (a ztamp), little-endian as the driver sends it.
    const SRI512: [u8; 8] = [1, 2, 3, 4, 5, 0x1B, 2, 0xD0];
    /// UID of a tag of a model pynab does not read.
    const UNKNOWN: [u8; 8] = [1, 2, 3, 4, 5, 6, 7, 8];

    fn parse(bytes: &[u8]) -> Result<Vec<Message>> {
        let mut input = bytes;
        let mut messages = Vec::new();
        while !input.is_empty() {
            messages.push(read_message(&mut input)?);
        }
        Ok(messages)
    }

    #[test]
    fn messages_du_pilote() -> Result<()> {
        let mut bytes = vec![UID];
        bytes.extend_from_slice(&SRI512);
        bytes.extend_from_slice(&[READ_MULTIPLE_BLOCKS, 2, 1, 2, 3, 4, 5, 6, 7, 8]);
        bytes.extend_from_slice(&[WRITE_MULTIPLE_BLOCKS, 1, 9, 9, 9, 9]);
        bytes.extend_from_slice(&[
            READ_SINGLE_BLOCK,
            1,
            2,
            3,
            4,
            WRITE_SINGLE_BLOCK,
            5,
            6,
            7,
            8,
        ]);
        bytes.extend_from_slice(&[READ_MULTIPLE_BLOCKS, 0]);
        assert_eq!(
            parse(&bytes)?,
            vec![
                (UID, SRI512.to_vec()),
                (READ_MULTIPLE_BLOCKS, vec![1, 2, 3, 4, 5, 6, 7, 8]),
                (WRITE_MULTIPLE_BLOCKS, vec![9, 9, 9, 9]),
                (READ_SINGLE_BLOCK, vec![1, 2, 3, 4]),
                (WRITE_SINGLE_BLOCK, vec![5, 6, 7, 8]),
                (READ_MULTIPLE_BLOCKS, Vec::new()),
            ]
        );
        Ok(())
    }

    #[test]
    fn en_tete_inconnu_saute_un_octet() -> Result<()> {
        let mut bytes = vec![b'x', 0, 0xFF, UID];
        bytes.extend_from_slice(&SRI512);
        assert_eq!(parse(&bytes)?, vec![(UID, SRI512.to_vec())]);
        Ok(())
    }

    /// A device giving one byte at a time, interrupted by a signal before
    /// each one (EINTR): the same messages.
    #[test]
    fn read_message_octet_par_octet_et_eintr() -> Result<()> {
        struct Trickle<'a> {
            bytes: &'a [u8],
            interrupted: bool,
        }
        impl Read for Trickle<'_> {
            fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
                self.interrupted = !self.interrupted;
                if self.interrupted {
                    return Err(std::io::ErrorKind::Interrupted.into());
                }
                let Some((first, rest)) = self.bytes.split_first() else {
                    return Ok(0);
                };
                let Some(slot) = buffer.first_mut() else {
                    return Ok(0);
                };
                *slot = *first;
                self.bytes = rest;
                Ok(1)
            }
        }
        let mut bytes = vec![b'x', UID];
        bytes.extend_from_slice(&SRI512);
        bytes.extend_from_slice(&[WRITE_MULTIPLE_BLOCKS, 1, 9, 8, 7, 6]);
        let mut input = Trickle {
            bytes: &bytes,
            interrupted: false,
        };
        assert_eq!(read_message(&mut input)?, (UID, SRI512.to_vec()));
        assert_eq!(
            read_message(&mut input)?,
            (WRITE_MULTIPLE_BLOCKS, vec![9, 8, 7, 6])
        );
        assert!(read_message(&mut input).is_err(), "end of the device");
        Ok(())
    }

    #[test]
    fn message_tronque_est_une_erreur() {
        assert!(read_message(&mut &[UID, 1, 2, 3][..]).is_err());
        assert!(read_message(&mut &[READ_MULTIPLE_BLOCKS][..]).is_err());
        assert!(read_message(&mut &[READ_MULTIPLE_BLOCKS, 10, 0, 0, 0, 0][..]).is_err());
        assert!(read_message(&mut &[WRITE_SINGLE_BLOCK, 1][..]).is_err());
        assert!(read_message(&mut &[b'x'][..]).is_err());
        assert!(read_message(&mut &[][..]).is_err());
    }

    #[test]
    fn commandes() -> Result<()> {
        let read = read_command(&SRI512);
        assert_eq!(read[0], READ_MULTIPLE_BLOCKS);
        assert_eq!(read[1..9], SRI512);
        assert_eq!(read[9], 10);
        assert_eq!(read[10..], st25tb::BLOCKS_TO_READ);
        let data = TagData::encode(3, 7, Some(b"1"));
        let write = write_command(&SRI512, &data).context("write command")?;
        assert_eq!(
            (write[0], &write[1..9], write[9], &write[10..12]),
            (WRITE_MULTIPLE_BLOCKS, &SRI512[..], 2, &[7u8, 8][..])
        );
        assert_eq!(write[12..], data[..]);
        // Whole blocks, 7 to 15 at most: never the system block.
        let full = write_command(&SRI512, &[0; st25tb::MAX_DATA_LENGTH]).context("full")?;
        assert_eq!((full[9], full[18]), (9, 15));
        assert_eq!(
            write_command(&SRI512, &[0; st25tb::MAX_DATA_LENGTH + 4]),
            None
        );
        assert_eq!(write_command(&SRI512, &[0; 6]), None);
        assert_eq!(write_command(&SRI512, &[]), None);
        Ok(())
    }

    /// A device refusing the first `W` with EPERM (a protected block), as
    /// the driver does: the message dropped, nothing sent.
    struct RefusingWrites {
        output: File,
        refused: bool,
    }

    impl Write for RefusingWrites {
        fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
            if !self.refused && buffer.first() == Some(&WRITE_MULTIPLE_BLOCKS) {
                self.refused = true;
                return Err(io::Error::from_raw_os_error(Errno::PERM.raw_os_error()));
            }
            self.output.write(buffer)
        }

        fn flush(&mut self) -> io::Result<()> {
            self.output.flush()
        }
    }

    /// A reader on a socket pair: the test plays the device (the driver).
    struct Device {
        inputs: mpsc::Sender<Input>,
        socket: UnixStream,
        fsm: std::thread::JoinHandle<Result<()>>,
        /// What the reader reports to the services.
        events: tokio::sync::mpsc::UnboundedReceiver<Detection>,
    }

    impl Device {
        fn start() -> Result<Device> {
            Device::start_with(|output| output)
        }

        /// The reader writing to `output(device)`.
        fn start_with<O: Write + Send + 'static>(output: impl FnOnce(File) -> O) -> Result<Device> {
            let (ours, socket) = UnixStream::pair()?;
            socket.set_read_timeout(Some(Duration::from_secs(5)))?;
            let (inputs, receiver) = mpsc::channel();
            let (events, reported) = tokio::sync::mpsc::unbounded_channel();
            let mut fsm = Fsm {
                output: output(File::from(OwnedFd::from(ours))),
                inbox: Inbox::new(receiver),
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

        /// The next command sent to the device, `length` bytes.
        fn request(&mut self, length: usize) -> Result<Vec<u8>> {
            let mut command = vec![0u8; length];
            self.socket.read_exact(&mut command)?;
            Ok(command)
        }

        fn answer(&self, header: u8, payload: &[u8]) -> Result<()> {
            Ok(self.inputs.send(Input::Message(header, payload.to_vec()))?)
        }

        /// Sends a write request.
        fn write(&self, kind: u8, id: &[u8], data: Vec<u8>) -> Result<oneshot::Receiver<bool>> {
            let (done, written) = oneshot::channel();
            self.inputs.send(Input::Write(WriteRequest {
                kind,
                id: id.to_vec(),
                data,
                done,
            }))?;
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

        /// A tag discovered and reported, then its removal waited for.
        fn discovered(&mut self, id: &[u8]) -> Result<Option<Detection>> {
            assert_eq!(self.request(1)?, [POLL_ONCE]);
            self.answer(UID, id)?;
            if st25tb_model(id).is_some() {
                assert_eq!(self.request(read_command(id).len())?, read_command(id));
                self.answer(READ_MULTIPLE_BLOCKS, &ztamp_blocks())?;
            }
            let detected = self.events.blocking_recv();
            assert_eq!(self.request(1)?, [POLL_REPEAT]);
            Ok(detected)
        }

        /// The device goes away: the reader stops with an error.
        fn close(self) -> bool {
            let _ = self.inputs.send(Input::Closed);
            self.fsm.join().is_ok_and(|result| result.is_err())
        }
    }

    /// Blocks 7-15 and 255 of a ztamp of the application 7, picture 3,
    /// unlocked.
    fn ztamp_blocks() -> Vec<u8> {
        let mut blocks = TagData::encode(3, 7, Some(b"1"));
        blocks.resize(st25tb::MAX_DATA_LENGTH, 0xFF);
        blocks.extend_from_slice(&[0xFF; st25tb::BLOCK_LENGTH]);
        blocks
    }

    /// The `W` command of Nabaztag data for a tag.
    fn write_request(id: &[u8], data: &[u8]) -> Result<Vec<u8>> {
        write_command(id, data).context("data that fit")
    }

    #[test]
    fn ztamp_lu_puis_retire() -> Result<()> {
        let mut device = Device::start()?;
        assert_eq!(device.request(1)?, [POLL_ONCE]);
        device.answer(UID, &SRI512)?;
        assert_eq!(
            device.request(read_command(&SRI512).len())?,
            read_command(&SRI512)
        );
        // A UID left from the discovery, then the answer.
        device.answer(UID, &SRI512)?;
        device.answer(READ_MULTIPLE_BLOCKS, &ztamp_blocks())?;
        let detected = device.events.blocking_recv().context("detected")?;
        assert_eq!(
            (detected.removed, detected.flags, detected.uid),
            (false, FORMATTED, uid(TYPE_ST25TB, &SRI512))
        );
        assert_eq!(
            detected.data.map(|d| (d.app, d.picture, d.text())),
            Some((7, 3, "1".to_owned()))
        );
        assert_eq!(device.request(1)?, [POLL_REPEAT]);
        let removed = device.events.blocking_recv().context("removed")?;
        assert_eq!(
            (removed.removed, removed.uid),
            (true, uid(TYPE_ST25TB, &SRI512))
        );
        assert_eq!(device.request(1)?, [POLL_ONCE]);
        assert!(device.close());
        Ok(())
    }

    /// The driver polls every 0.51 s: a tag missing two polls (1.53 s
    /// between two UIDs) is still there.
    #[test]
    fn deux_cycles_manques_ne_retirent_pas_le_tag() -> Result<()> {
        let mut device = Device::start()?;
        device.discovered(&UNKNOWN)?;
        for _ in 0..2 {
            device.answer(UID, &UNKNOWN)?;
            std::thread::sleep(Duration::from_millis(1600));
            assert!(device.events.try_recv().is_err(), "not removed");
        }
        device.answer(UID, &UNKNOWN)?;
        let removed = device.events.blocking_recv();
        assert_eq!(removed.map(|d| d.removed), Some(true));
        assert!(device.close());
        Ok(())
    }

    /// Another tag in the field (anticollision) neither means that the tag
    /// left nor keeps it: removed REMOVED_TIMEOUT after its last UID.
    #[test]
    fn un_autre_tag_ne_retient_ni_ne_retire_le_tag() -> Result<()> {
        let mut device = Device::start()?;
        device.discovered(&UNKNOWN)?;
        device.answer(UID, &UNKNOWN)?;
        let last_seen = Instant::now();
        let removed = loop {
            device.answer(UID, &[9; 8])?;
            std::thread::sleep(TICK);
            if let Ok(removed) = device.events.try_recv() {
                break removed;
            }
            assert!(last_seen.elapsed() < REMOVED_TIMEOUT * 2, "never removed");
        };
        assert!(last_seen.elapsed() >= REMOVED_TIMEOUT, "removed too early");
        assert_eq!(
            (removed.removed, removed.uid),
            (true, uid(TYPE_ST25TB, &UNKNOWN))
        );
        assert_eq!(device.request(1)?, [POLL_ONCE]);
        assert!(device.close());
        Ok(())
    }

    /// One tag swapped for another: the first removed, then the second
    /// discovered.
    #[test]
    fn tag_echange_pendant_l_attente_du_retrait() -> Result<()> {
        let other = [9u8; 8];
        let mut device = Device::start()?;
        device.discovered(&UNKNOWN)?;
        let removed = loop {
            device.answer(UID, &other)?;
            std::thread::sleep(TICK);
            if let Ok(removed) = device.events.try_recv() {
                break removed;
            }
        };
        assert_eq!(
            (removed.removed, removed.uid),
            (true, uid(TYPE_ST25TB, &UNKNOWN))
        );
        assert_eq!(device.request(1)?, [POLL_ONCE]);
        device.answer(UID, &other)?;
        let detected = device.events.blocking_recv().context("detected")?;
        assert_eq!(
            (detected.removed, detected.uid),
            (false, uid(TYPE_ST25TB, &other))
        );
        assert_eq!(device.request(1)?, [POLL_REPEAT]);
        assert!(device.close());
        Ok(())
    }

    /// Not an ST tag pynab reads: reported at once, without reading it.
    #[test]
    fn tag_inconnu_signale_sans_lecture() -> Result<()> {
        let mut device = Device::start()?;
        let detected = device.discovered(&UNKNOWN)?;
        assert_eq!(
            detected.map(|d| (d.flags, d.info)),
            Some((UNKNOWN_PICC, None))
        );
        assert!(device.close());
        Ok(())
    }

    /// An answer of the wrong size: the tag is reported, unread.
    #[test]
    fn reponse_de_lecture_tronquee() -> Result<()> {
        let mut device = Device::start()?;
        assert_eq!(device.request(1)?, [POLL_ONCE]);
        device.answer(UID, &SRI512)?;
        assert_eq!(
            device.request(read_command(&SRI512).len())?,
            read_command(&SRI512)
        );
        device.answer(READ_MULTIPLE_BLOCKS, &[0xFF; 8])?;
        let detected = device.events.blocking_recv();
        assert_eq!(detected.map(|d| d.flags), Some(UNKNOWN_PICC));
        assert_eq!(device.request(1)?, [POLL_REPEAT]);
        assert!(device.close());
        Ok(())
    }

    /// pynab: a tag taken off before it was read is only reported removed;
    /// the read given up, then the discovery again.
    #[test]
    fn tag_retire_avant_la_lecture() -> Result<()> {
        let mut device = Device::start()?;
        assert_eq!(device.request(1)?, [POLL_ONCE]);
        device.answer(UID, &SRI512)?;
        assert_eq!(
            device.request(read_command(&SRI512).len())?,
            read_command(&SRI512)
        );
        assert_eq!(device.request(1)?, [IDLE], "after ANSWER_TIMEOUT");
        let removed = device.events.blocking_recv();
        assert_eq!(removed.map(|d| d.removed), Some(true));
        assert_eq!(device.request(1)?, [POLL_ONCE]);
        assert!(device.events.try_recv().is_err());
        assert!(device.close());
        Ok(())
    }

    /// pynab #389: a written tag is not reported as a new tag; its removal
    /// is waited for, as after a read.
    #[test]
    fn tag_ecrit_n_est_pas_redecouvert() -> Result<()> {
        let mut device = Device::start()?;
        assert_eq!(device.request(1)?, [POLL_ONCE]);
        let data = TagData::encode(0, 12, None);
        let written = device.write(TYPE_ST25TB, &SRI512, data.clone())?;
        let command = write_request(&SRI512, &data)?;
        assert_eq!(device.request(command.len())?, command);
        device.answer(WRITE_MULTIPLE_BLOCKS, &data)?;
        assert_eq!(written.blocking_recv(), Ok(true));
        assert_eq!(device.request(1)?, [POLL_REPEAT]);
        let removed = device.events.blocking_recv();
        assert_eq!(removed.map(|d| d.removed), Some(true));
        assert!(device.events.try_recv().is_err());
        assert!(device.close());
        Ok(())
    }

    #[test]
    fn relecture_differente_repond_non() -> Result<()> {
        let mut device = Device::start()?;
        assert_eq!(device.request(1)?, [POLL_ONCE]);
        let data = TagData::encode(0, 12, None);
        let written = device.write(TYPE_ST25TB, &SRI512, data.clone())?;
        let command = write_request(&SRI512, &data)?;
        assert_eq!(device.request(command.len())?, command);
        let mut other = data.clone();
        other[0] ^= 0xFF;
        device.answer(WRITE_MULTIPLE_BLOCKS, &other)?;
        assert_eq!(written.blocking_recv(), Ok(false));
        assert_eq!(device.request(1)?, [POLL_ONCE]);
        assert!(device.close());
        Ok(())
    }

    /// An answer that is not as many blocks as written is not its answer.
    #[test]
    fn reponse_w_de_taille_differente_repond_non() -> Result<()> {
        let mut device = Device::start()?;
        assert_eq!(device.request(1)?, [POLL_ONCE]);
        let data = TagData::encode(0, 12, Some(b"radio"));
        let written = device.write(TYPE_ST25TB, &SRI512, data.clone())?;
        let command = write_request(&SRI512, &data)?;
        assert_eq!(device.request(command.len())?, command);
        device.answer(WRITE_MULTIPLE_BLOCKS, &data[..st25tb::BLOCK_LENGTH])?;
        assert_eq!(written.blocking_recv(), Ok(false));
        assert_eq!(device.request(1)?, [POLL_ONCE]);
        assert!(device.close());
        Ok(())
    }

    /// Not an ST25TB, no data, or too much: refused without a command.
    #[test]
    fn ecriture_impossible_repond_non() -> Result<()> {
        let mut device = Device::start()?;
        assert_eq!(device.request(1)?, [POLL_ONCE]);
        let t2t = device.write(
            TYPE_T2T,
            &[4, 1, 2, 3, 4, 5, 6],
            TagData::encode(0, 12, None),
        )?;
        assert_eq!(t2t.blocking_recv(), Ok(false));
        assert_eq!(device.request(1)?, [POLL_ONCE]);
        for data in [Vec::new(), vec![0; st25tb::MAX_DATA_LENGTH + 4]] {
            let refused = device.write(TYPE_ST25TB, &SRI512, data)?;
            assert_eq!(refused.blocking_recv(), Ok(false));
            assert_eq!(device.request(1)?, [POLL_ONCE]);
        }
        assert!(device.close());
        Ok(())
    }

    /// A write abandoned by nabd (tag not found in time): the driver idle,
    /// so that it is not written later.
    #[test]
    fn ecriture_abandonnee() -> Result<()> {
        let mut device = Device::start()?;
        assert_eq!(device.request(1)?, [POLL_ONCE]);
        let data = TagData::encode(0, 12, None);
        let written = device.write(TYPE_ST25TB, &SRI512, data.clone())?;
        device.request(write_request(&SRI512, &data)?.len())?;
        drop(written);
        assert_eq!(device.request(1)?, [IDLE]);
        assert_eq!(device.request(1)?, [POLL_ONCE]);
        assert!(device.close());
        Ok(())
    }

    /// The driver refuses the write (EPERM, a protected block): answered
    /// "not written", and the reader goes on discovering tags.
    #[test]
    fn envoi_refuse_eperm_repond_non_sans_arreter_le_lecteur() -> Result<()> {
        let mut device = Device::start_with(|output| RefusingWrites {
            output,
            refused: false,
        })?;
        assert_eq!(device.request(1)?, [POLL_ONCE]);
        let written = device.write(TYPE_ST25TB, &SRI512, TagData::encode(0, 12, None))?;
        assert_eq!(written.blocking_recv(), Ok(false));
        assert_eq!(device.request(1)?, [POLL_ONCE]);
        device.answer(UID, &UNKNOWN)?;
        assert_eq!(
            device.events.blocking_recv().map(|d| d.removed),
            Some(false),
            "still discovering"
        );
        assert!(device.close());
        Ok(())
    }

    /// A write abandoned once the driver wrote the tag: its `W` comes just
    /// before the driver gets `i`. It is dropped, not taken for the answer
    /// of the next write.
    #[test]
    fn abandon_apres_ecriture_jette_le_w_tardif() -> Result<()> {
        let other = [9, 8, 7, 6, 5, 0x1B, 2, 0xD0];
        let mut device = Device::start()?;
        assert_eq!(device.request(1)?, [POLL_ONCE]);
        let data = TagData::encode(0, 12, None);
        let abandoned = device.write(TYPE_ST25TB, &SRI512, data.clone())?;
        device.request(write_request(&SRI512, &data)?.len())?;
        drop(abandoned);
        assert_eq!(device.request(1)?, [IDLE]);
        // Sent by the driver before it read the i.
        device.answer(WRITE_MULTIPLE_BLOCKS, &data)?;
        assert_eq!(device.request(1)?, [POLL_ONCE]);
        let mut written = device.write(TYPE_ST25TB, &other, data.clone())?;
        let command = write_request(&other, &data)?;
        assert_eq!(device.request(command.len())?, command);
        std::thread::sleep(TICK * 2);
        assert_eq!(
            written.try_recv(),
            Err(oneshot::error::TryRecvError::Empty),
            "not written yet"
        );
        device.answer(WRITE_MULTIPLE_BLOCKS, &data)?;
        assert_eq!(written.blocking_recv(), Ok(true));
        assert!(device.close());
        Ok(())
    }

    /// The late answer of an abandoned write (written as the command was
    /// replaced) is not taken for the answer of the next write, queued
    /// meanwhile: the answers carry no UID.
    #[test]
    fn ecriture_suivante_ignore_la_reponse_perimee() -> Result<()> {
        let other = [9, 8, 7, 6, 5, 0x1B, 2, 0xD0];
        let mut device = Device::start()?;
        assert_eq!(device.request(1)?, [POLL_ONCE]);
        let data = TagData::encode(0, 12, None);
        let abandoned = device.write(TYPE_ST25TB, &SRI512, data.clone())?;
        device.request(write_request(&SRI512, &data)?.len())?;
        let mut written = device.write(TYPE_ST25TB, &other, data.clone())?;
        drop(abandoned);
        assert_eq!(device.request(1)?, [IDLE]);
        device.answer(WRITE_MULTIPLE_BLOCKS, &data)?;
        let command = write_request(&other, &data)?;
        assert_eq!(device.request(command.len())?, command);
        std::thread::sleep(TICK * 2);
        assert_eq!(
            written.try_recv(),
            Err(oneshot::error::TryRecvError::Empty),
            "not written yet"
        );
        device.answer(WRITE_MULTIPLE_BLOCKS, &data)?;
        assert_eq!(written.blocking_recv(), Ok(true));
        assert!(device.close());
        Ok(())
    }

    /// A write request while a tag is read: the read reported, then the
    /// write.
    #[test]
    fn ecriture_pendant_la_lecture() -> Result<()> {
        let mut device = Device::start()?;
        assert_eq!(device.request(1)?, [POLL_ONCE]);
        device.answer(UID, &SRI512)?;
        assert_eq!(
            device.request(read_command(&SRI512).len())?,
            read_command(&SRI512)
        );
        let data = TagData::encode(0, 12, None);
        let written = device.write(TYPE_ST25TB, &SRI512, data.clone())?;
        device.answer(READ_MULTIPLE_BLOCKS, &ztamp_blocks())?;
        let detected = device.events.blocking_recv();
        assert_eq!(
            detected.map(|d| (d.removed, d.flags)),
            Some((false, FORMATTED))
        );
        assert_eq!(device.request(1)?, [POLL_REPEAT]);
        let command = write_request(&SRI512, &data)?;
        assert_eq!(device.request(command.len())?, command);
        device.answer(WRITE_MULTIPLE_BLOCKS, &data)?;
        assert_eq!(written.blocking_recv(), Ok(true));
        assert_eq!(device.request(1)?, [POLL_REPEAT]);
        assert!(device.close());
        Ok(())
    }

    /// pynab #413: the driver idle while the microphone records, the
    /// discovery again after.
    #[test]
    fn pause_coupe_la_decouverte_jusqu_a_la_reprise() -> Result<()> {
        let mut device = Device::start()?;
        assert_eq!(device.request(1)?, [POLL_ONCE]);
        let paused = device.reader().pause();
        assert_eq!(device.request(1)?, [IDLE]);
        assert!(device.silent(TICK * 3)?, "no discovery while paused");
        drop(paused);
        assert_eq!(device.request(1)?, [POLL_ONCE]);
        assert!(device.close());
        Ok(())
    }

    /// A pause while a tag is read: the read given up (its late answer
    /// dropped), nothing reported, the field off until the end of the
    /// pause, then the tag discovered and read again.
    #[test]
    fn pause_pendant_la_lecture_n_allume_pas_le_champ() -> Result<()> {
        let mut device = Device::start()?;
        assert_eq!(device.request(1)?, [POLL_ONCE]);
        device.answer(UID, &SRI512)?;
        assert_eq!(
            device.request(read_command(&SRI512).len())?,
            read_command(&SRI512)
        );
        let paused = device.reader().pause();
        assert_eq!(device.request(1)?, [IDLE]);
        device.answer(READ_MULTIPLE_BLOCKS, &ztamp_blocks())?;
        assert!(device.silent(TICK * 3)?, "the field off while paused");
        assert!(device.events.try_recv().is_err(), "nothing reported");
        drop(paused);
        let detected = device.discovered(&SRI512)?;
        assert_eq!(
            detected.map(|d| (d.removed, d.flags)),
            Some((false, FORMATTED))
        );
        assert!(device.events.try_recv().is_err());
        assert!(device.close());
        Ok(())
    }

    /// pynab #413: idle while paused, then the discovery again; a tag on
    /// the nose meanwhile is only followed until its removal.
    #[test]
    fn pause_pendant_un_tag_pose() -> Result<()> {
        let mut device = Device::start()?;
        assert!(device.discovered(&UNKNOWN)?.is_some());
        let paused = device.reader().pause();
        assert_eq!(device.request(1)?, [IDLE]);
        assert!(device.silent(REMOVED_TIMEOUT + TICK)?);
        drop(paused);
        assert_eq!(device.request(1)?, [POLL_REPEAT]);
        let removed = device.events.blocking_recv();
        assert_eq!(removed.map(|d| d.removed), Some(true));
        assert!(device.events.try_recv().is_err());
        assert_eq!(device.request(1)?, [POLL_ONCE]);
        assert!(device.close());
        Ok(())
    }

    /// A pause while the tag to write is waited for: the driver idle until
    /// its end, then the write sent again.
    #[test]
    fn pause_pendant_l_ecriture_met_le_pilote_au_repos() -> Result<()> {
        let mut device = Device::start()?;
        assert_eq!(device.request(1)?, [POLL_ONCE]);
        let data = TagData::encode(0, 12, None);
        let written = device.write(TYPE_ST25TB, &SRI512, data.clone())?;
        let command = write_request(&SRI512, &data)?;
        assert_eq!(device.request(command.len())?, command);
        let paused = device.reader().pause();
        assert_eq!(device.request(1)?, [IDLE]);
        assert!(device.silent(TICK * 3)?, "no write while paused");
        drop(paused);
        assert_eq!(device.request(command.len())?, command);
        device.answer(WRITE_MULTIPLE_BLOCKS, &data)?;
        assert_eq!(written.blocking_recv(), Ok(true));
        assert_eq!(device.request(1)?, [POLL_REPEAT]);
        assert!(device.close());
        Ok(())
    }

    /// A write request during a pause waits for its end.
    #[test]
    fn ecriture_attend_la_fin_de_la_pause() -> Result<()> {
        let mut device = Device::start()?;
        assert_eq!(device.request(1)?, [POLL_ONCE]);
        let paused = device.reader().pause();
        assert_eq!(device.request(1)?, [IDLE]);
        let data = TagData::encode(0, 12, None);
        let written = device.write(TYPE_ST25TB, &SRI512, data.clone())?;
        assert!(device.silent(TICK * 3)?, "no write while paused");
        drop(paused);
        let command = write_request(&SRI512, &data)?;
        assert_eq!(device.request(command.len())?, command);
        device.answer(WRITE_MULTIPLE_BLOCKS, &data)?;
        assert_eq!(written.blocking_recv(), Ok(true));
        assert!(device.close());
        Ok(())
    }
}
