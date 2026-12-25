//! Tag reader of the simulated rabbit ([`super::Reader::simulated`]): no
//! device, the tags are put on the nose and taken off by the `sim` packet
//! ([`super::Reader::place`], [`super::Reader::remove`]).
//!
//! The procedure is that of the real readers ([`super::Fsm`]), without
//! the radio: what is on the nose is known at once, so nothing is polled
//! and no exchange times out. A tag put on the nose is read and reported
//! "detected", decoded as the real readers decode it (the blocks of an
//! ST25TB, the NDEF data area of a T2T), then followed until it is taken
//! off: "removed"; put on again while followed, it was lifted: "removed"
//! then "detected". The reader keeps the last tags taken off, so that one
//! put back is read as it was last taken off (written meanwhile). A write
//! request writes the tag on the nose if it is the one asked, then
//! follows it until its removal, never reported again (pynab #389); a
//! failed write goes back to discovery. Without its tag, the request waits
//! until abandoned (the timeout of rfid_write), as the real reader looks
//! for its tag, discovering nothing else meanwhile. The write requests and
//! pauses are taken as by the real readers ([`super::Inbox`]).
//!
//! While the discovery is paused (pynab #413), nothing is read, reported
//! nor written: as the real reader looks for its tag again at the end of
//! the pause, a tag followed and still there is not reported again, a tag
//! gone is reported removed then, and a tag put on meanwhile detected.

use std::collections::VecDeque;
use std::sync::mpsc;

use serde_json::{Map, json};
use tokio::sync::mpsc::UnboundedSender;

use super::{
    Detection, Inbox, Input, TICK, TYPE_ST25TB, TYPE_T2T, Tag, UNKNOWN_PICC, WriteRequest,
    detected, removed, st25tb, st25tb_detection, st25tb_model, t2t_detection, valid_uid_length,
};
use crate::ndef::{self, Record};

/// Data area of a simulated T2T tag: that of an NTAG213 (144 bytes, from
/// block 4).
const T2T_AREA: usize = 144;
/// Tags taken off kept by the reader, at most (the oldest forgotten).
const KEPT_TAGS: usize = 16;

/// A tag of the simulated rabbit: what a reader reads of it.
struct SimulatedTag {
    kind: u8,
    /// Identifier as the reader gives it (little-endian for ST25TB).
    id: Vec<u8>,
    /// ST25TB: its [`st25tb::BLOCKS_TO_READ`], the user blocks 7-15 then
    /// the system block; T2T: its NDEF data area, unlocked.
    memory: Vec<u8>,
}

impl SimulatedTag {
    /// A blank tag, ST25TB (user blocks erased, unlocked) or T2T (NDEF
    /// formatted, empty), its identifier as the reader gives it; None for
    /// another type or an identifier of the wrong length.
    fn blank(kind: u8, id: Vec<u8>) -> Option<SimulatedTag> {
        if !valid_uid_length(kind, id.len()) {
            return None;
        }
        let memory = match kind {
            TYPE_ST25TB => vec![0xFF; st25tb::BLOCKS_TO_READ.len() * st25tb::BLOCK_LENGTH],
            TYPE_T2T => {
                // An empty NDEF message, then the terminator.
                let mut area = vec![0; T2T_AREA];
                area[..3].copy_from_slice(&[0x03, 0x00, 0xFE]);
                area
            }
            _ => return None,
        };
        Some(SimulatedTag { kind, id, memory })
    }

    fn is(&self, kind: u8, id: &[u8]) -> bool {
        self.kind == kind && self.id == id
    }

    /// Writes Nabaztag data (TagData::encode) as the readers write them:
    /// from the first data block of an ST25TB, in the NDEF message of a
    /// T2T; false if they do not fit.
    fn write(&mut self, data: &[u8]) -> bool {
        match self.kind {
            TYPE_ST25TB if st25tb::fits(data) => {
                // At most the 36 bytes of the user blocks, of the 40 read.
                self.memory[..data.len()].copy_from_slice(data);
                true
            }
            TYPE_ST25TB => false,
            _ => {
                let record = Record {
                    tnf: ndef::TNF_EXTERNAL,
                    kind: ndef::NABAZTAG_TYPE.to_vec(),
                    id: Vec::new(),
                    payload: data.to_vec(),
                };
                ndef::replace_message(&self.memory, &ndef::encode_record(&record))
                    .map(|area| self.memory = area)
                    .is_some()
            }
        }
    }

    /// The tag as the reader sees it (the SAK of an NTAG for a T2T).
    fn tag(&self) -> Tag {
        let info = match self.kind {
            TYPE_T2T => Map::from_iter([("sak".to_owned(), json!(0))]),
            _ => Map::new(),
        };
        Tag {
            kind: self.kind,
            id: self.id.clone(),
            info,
        }
    }

    /// What the NFC reader reports of it once read.
    fn detection(&self) -> Detection {
        let tag = self.tag();
        match self.kind {
            TYPE_ST25TB => match st25tb_model(&self.id) {
                Some(model) => st25tb_detection(&tag, model, Some(&self.memory)),
                None => detected(&tag, UNKNOWN_PICC, None, None),
            },
            _ => t2t_detection(&tag, &self.memory, false),
        }
    }
}

/// The simulated reader's state machine.
pub(super) struct Fsm {
    events: UnboundedSender<Detection>,
    /// The inputs, write requests queued and pauses noted as by the real
    /// readers.
    inbox: Inbox,
    /// The tag on the nose.
    nose: Option<SimulatedTag>,
    /// The tags taken off, the last one first.
    kept: VecDeque<SimulatedTag>,
    /// The tag reported "detected" (or written), followed until its
    /// removal.
    followed: Option<Tag>,
    /// The write request looking for its tag, out of the queue.
    looking: Option<WriteRequest>,
}

impl Fsm {
    pub(super) fn new(events: UnboundedSender<Detection>, inbox: Inbox) -> Fsm {
        Fsm {
            events,
            inbox,
            nose: None,
            kept: VecDeque::new(),
            followed: None,
            looking: None,
        }
    }

    /// Runs until every handle of the reader is dropped. The inputs are
    /// awaited for a [`TICK`] at most, for a write request looking for its
    /// tag to see itself abandoned.
    pub(super) fn run(mut self) {
        loop {
            self.settle();
            match self.inbox.inputs.recv_timeout(TICK) {
                Ok(input) => self.take(input),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    fn take(&mut self, input: Input) {
        match self.inbox.take(input) {
            Some(Input::Place { kind, id }) => self.place(kind, id),
            Some(Input::Remove) => self.take_off(),
            _ => {}
        }
    }

    /// Puts a tag on the nose, as it was last taken off (blank the first
    /// time). The tag already there was lifted: removed then detected
    /// again, unless paused (the real reader then finds it again at the
    /// end of the pause, and reports nothing).
    fn place(&mut self, kind: u8, id: Vec<u8>) {
        if self.nose.as_ref().is_some_and(|tag| tag.is(kind, &id)) {
            if !self.inbox.paused
                && let Some(followed) = self
                    .followed
                    .take_if(|followed| followed.kind == kind && followed.id == id)
            {
                self.report(removed(&followed));
            }
            return;
        }
        self.take_off();
        let kept = self
            .kept
            .iter()
            .position(|tag| tag.is(kind, &id))
            .and_then(|index| self.kept.remove(index));
        self.nose = kept.or_else(|| SimulatedTag::blank(kind, id));
        if self.nose.is_none() {
            tracing::warn!(
                kind,
                "simulated tag reader: invalid tag, not put on the nose"
            );
        }
    }

    /// Takes the tag off the nose, and keeps it.
    fn take_off(&mut self) {
        if let Some(tag) = self.nose.take() {
            self.kept.push_front(tag);
            self.kept.truncate(KEPT_TAGS);
        }
    }

    fn report(&self, detection: Detection) {
        let _ = self.events.send(detection);
    }

    /// Does what the reader does of what is on its nose: the write
    /// requests first, then the removal of the tag followed, and the
    /// detection of a new one. Nothing while paused.
    fn settle(&mut self) {
        if self.inbox.paused {
            return;
        }
        while let Some(request) = self
            .looking
            .take()
            .or_else(|| self.inbox.writes.pop_front())
        {
            // The real reader leaves the removal detection for the write.
            self.followed = None;
            if request.done.is_closed() {
                tracing::info!("simulated tag reader: write abandoned (tag not found in time)");
                continue;
            }
            let Some(tag) = self
                .nose
                .as_mut()
                .filter(|tag| tag.is(request.kind, &request.id))
            else {
                // Looked for until it comes or the request is abandoned.
                self.looking = Some(request);
                return;
            };
            let written = tag.write(&request.data);
            if written {
                self.followed = Some(tag.tag());
            }
            let _ = request.done.send(written);
        }
        let on_nose = |followed: &Tag| self.nose.as_ref().is_some_and(|tag| tag.id == followed.id);
        if let Some(followed) = self.followed.take_if(|followed| !on_nose(followed)) {
            self.report(removed(&followed));
        }
        if self.followed.is_none()
            && let Some(tag) = &self.nose
        {
            self.report(tag.detection());
            self.followed = Some(tag.tag());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{CLEAR, FORMATTED, MAX_PENDING_WRITES, Reader, TYPE_ISO14443B};
    use super::*;
    use crate::ndef::TagData;
    use tokio::sync::{mpsc::UnboundedReceiver, oneshot};

    /// An SRI512 (its UID little-endian, as the reader gives it).
    const SRI512: [u8; 8] = [1, 2, 3, 4, 5, 0x1B, 2, 0xD0];
    const NTAG: [u8; 7] = [4, 1, 2, 3, 4, 5, 6];

    /// A reader fed by hand ([`feed`]), its inputs never received.
    fn fsm() -> (Fsm, UnboundedReceiver<Detection>) {
        let (events, reported) = tokio::sync::mpsc::unbounded_channel();
        let (_, inputs) = mpsc::channel();
        (Fsm::new(events, Inbox::new(inputs)), reported)
    }

    /// Gives the input to the reader, which does what follows.
    fn feed(fsm: &mut Fsm, input: Input) {
        fsm.take(input);
        fsm.settle();
    }

    fn place(fsm: &mut Fsm, kind: u8, id: &[u8]) {
        let id = id.to_vec();
        feed(fsm, Input::Place { kind, id });
    }

    fn radio() -> Vec<u8> {
        TagData::encode(3, 12, Some(b"radio"))
    }

    fn write(fsm: &mut Fsm, kind: u8, id: &[u8]) -> oneshot::Receiver<bool> {
        let (done, written) = oneshot::channel();
        let (id, data) = (id.to_vec(), radio());
        feed(
            fsm,
            Input::Write(WriteRequest {
                kind,
                id,
                data,
                done,
            }),
        );
        written
    }

    /// The events reported so far: (removed, flags, app).
    fn reported(events: &mut UnboundedReceiver<Detection>) -> Vec<(bool, u8, Option<u8>)> {
        std::iter::from_fn(|| events.try_recv().ok())
            .map(|d| (d.removed, d.flags, d.data.map(|data| data.app)))
            .collect()
    }

    /// Blank tags, decoded as the real readers decode them; no other type,
    /// nor a UID of the wrong length.
    #[test]
    fn blank_tags() {
        let blank = |kind, id: &[u8]| SimulatedTag::blank(kind, id.to_vec());
        assert!(blank(TYPE_ST25TB, &NTAG).is_none());
        assert!(blank(TYPE_T2T, &SRI512).is_none());
        assert!(blank(TYPE_ISO14443B, &[1; 4]).is_none());
        let st25tb = blank(TYPE_ST25TB, &SRI512).map(|tag| tag.detection());
        assert_eq!(st25tb.as_ref().map(|d| d.flags), Some(CLEAR));
        assert_eq!(
            st25tb
                .and_then(|d| d.info)
                .and_then(|info| info.get("model").cloned()),
            Some(json!("SRI512"))
        );
        let t2t = blank(TYPE_T2T, &NTAG).map(|tag| tag.detection());
        assert_eq!(t2t.map(|d| (d.flags, d.uid)), Some((CLEAR, NTAG.to_vec())));
        // An ST25TB of a model pynab does not read: reported unread.
        let unknown = blank(TYPE_ST25TB, &[0; 8]).map(|tag| tag.detection().flags);
        assert_eq!(unknown, Some(UNKNOWN_PICC));
        let mut st25tb = blank(TYPE_ST25TB, &SRI512);
        assert_eq!(st25tb.as_mut().map(|tag| tag.write(&[0; 40])), Some(false));
        assert_eq!(st25tb.as_mut().map(|tag| tag.write(&[0; 6])), Some(false));
    }

    /// Put on, read once, written without being reported again (pynab
    /// #389), taken off; put back, read with its new data (both types).
    #[test]
    fn placed_written_removed() {
        for (kind, id) in [(TYPE_ST25TB, &SRI512[..]), (TYPE_T2T, &NTAG[..])] {
            let (mut fsm, mut events) = fsm();
            place(&mut fsm, kind, id);
            assert_eq!(reported(&mut events), [(false, CLEAR, None)]);
            let mut written = write(&mut fsm, kind, id);
            assert_eq!(written.try_recv(), Ok(true));
            assert!(reported(&mut events).is_empty(), "pynab #389");
            feed(&mut fsm, Input::Remove);
            assert_eq!(reported(&mut events), [(true, 0, None)]);
            place(&mut fsm, kind, id);
            let detection = events.try_recv().ok();
            assert_eq!(detection.as_ref().map(|d| d.flags), Some(FORMATTED));
            assert_eq!(
                detection
                    .and_then(|d| d.data)
                    .map(|d| (d.app, d.picture, d.text())),
                Some((12, 3, "radio".to_owned()))
            );
        }
    }

    /// A written T2T read with its NDEF records; another tag in its place:
    /// the first removed, the other detected; an invalid tag: the nose
    /// empty.
    #[test]
    fn tag_swapped() {
        let (mut fsm, mut events) = fsm();
        place(&mut fsm, TYPE_T2T, &NTAG);
        assert_eq!(write(&mut fsm, TYPE_T2T, &NTAG).try_recv(), Ok(true));
        feed(&mut fsm, Input::Remove);
        place(&mut fsm, TYPE_T2T, &NTAG);
        let ndef = std::iter::from_fn(|| events.try_recv().ok())
            .last()
            .and_then(|d| d.info)
            .and_then(|info| info.get("ndef").cloned());
        assert_eq!(
            ndef.and_then(|ndef| ndef[0].get("tnf").cloned()),
            Some(json!(4))
        );
        place(&mut fsm, TYPE_ST25TB, &SRI512);
        assert_eq!(
            reported(&mut events),
            [(true, 0, None), (false, CLEAR, None)]
        );
        place(&mut fsm, TYPE_ISO14443B, &[1; 4]);
        assert_eq!(reported(&mut events), [(true, 0, None)]);
    }

    /// The tag on the nose put on again was lifted: removed then detected,
    /// left in place; during a pause, nothing reported, as the real reader
    /// finds the same tag at the end of the pause.
    #[test]
    fn same_tag_put_on_again() {
        let (mut fsm, mut events) = fsm();
        place(&mut fsm, TYPE_ST25TB, &SRI512);
        assert_eq!(reported(&mut events), [(false, CLEAR, None)]);
        place(&mut fsm, TYPE_ST25TB, &SRI512);
        assert_eq!(
            reported(&mut events),
            [(true, 0, None), (false, CLEAR, None)]
        );
        assert!(fsm.kept.is_empty(), "left on the nose");
        feed(&mut fsm, Input::Pause);
        place(&mut fsm, TYPE_ST25TB, &SRI512);
        feed(&mut fsm, Input::Resume);
        assert!(reported(&mut events).is_empty());
    }

    /// Without its tag, a write waits, the discovery stopped; abandoned
    /// (rfid_write timed out), the tag on the nose is discovered again; the
    /// tag put on, it is written.
    #[test]
    fn write_waits_for_its_tag() {
        let (mut fsm, mut events) = fsm();
        let mut written = write(&mut fsm, TYPE_ST25TB, &SRI512);
        place(&mut fsm, TYPE_T2T, &NTAG);
        assert_eq!(written.try_recv(), Err(oneshot::error::TryRecvError::Empty));
        assert!(
            reported(&mut events).is_empty(),
            "no discovery during a write"
        );
        drop(written);
        fsm.settle();
        assert_eq!(reported(&mut events), [(false, CLEAR, None)]);
        let mut written = write(&mut fsm, TYPE_ST25TB, &SRI512);
        place(&mut fsm, TYPE_ST25TB, &SRI512);
        assert_eq!(written.try_recv(), Ok(true));
        assert!(
            reported(&mut events).is_empty(),
            "the T2T left for the write, unseen"
        );
        feed(&mut fsm, Input::Remove);
        assert_eq!(reported(&mut events), [(true, 0, None)]);
    }

    /// pynab #413: nothing read, reported or written while paused; at the
    /// end of the pause, the tag put back not reported again, a write done
    /// first, a tag gone reported removed.
    #[test]
    fn nothing_seen_while_paused() {
        let (mut fsm, mut events) = fsm();
        place(&mut fsm, TYPE_ST25TB, &SRI512);
        assert_eq!(reported(&mut events), [(false, CLEAR, None)]);
        feed(&mut fsm, Input::Pause);
        feed(&mut fsm, Input::Remove);
        place(&mut fsm, TYPE_ST25TB, &SRI512);
        feed(&mut fsm, Input::Resume);
        assert!(
            reported(&mut events).is_empty(),
            "the same tag, still followed"
        );
        feed(&mut fsm, Input::Pause);
        place(&mut fsm, TYPE_T2T, &NTAG);
        let mut written = write(&mut fsm, TYPE_T2T, &NTAG);
        assert!(reported(&mut events).is_empty());
        assert_eq!(written.try_recv(), Err(oneshot::error::TryRecvError::Empty));
        feed(&mut fsm, Input::Resume);
        assert_eq!(written.try_recv(), Ok(true));
        // The write first, as the real reader: the ST25TB's removal unseen.
        assert!(reported(&mut events).is_empty());
        feed(&mut fsm, Input::Pause);
        feed(&mut fsm, Input::Remove);
        place(&mut fsm, TYPE_ST25TB, &SRI512);
        assert!(reported(&mut events).is_empty());
        feed(&mut fsm, Input::Resume);
        assert_eq!(
            reported(&mut events),
            [(true, 0, None), (false, CLEAR, None)]
        );
    }

    /// As the real reader: one write request looking for its tag, and
    /// MAX_PENDING_WRITES queued, the next one answered false at once; the
    /// oldest of KEPT_TAGS + 1 tags taken off forgotten.
    #[test]
    fn writes_and_kept_tags_bounded() {
        let (mut fsm, _events) = fsm();
        let mut answers: Vec<_> = (0..=MAX_PENDING_WRITES + 1)
            .map(|_| write(&mut fsm, TYPE_ST25TB, &SRI512))
            .collect();
        assert_eq!(
            answers.pop().map(|mut answer| answer.try_recv()),
            Some(Ok(false))
        );
        assert!(
            answers
                .iter_mut()
                .all(|answer| answer.try_recv() == Err(oneshot::error::TryRecvError::Empty))
        );
        assert!(fsm.looking.is_some());
        assert_eq!(fsm.inbox.writes.len(), MAX_PENDING_WRITES);
        let last = u8::try_from(KEPT_TAGS).unwrap_or(u8::MAX);
        for byte in 0..=last {
            place(&mut fsm, TYPE_ST25TB, &[byte; 8]);
        }
        feed(&mut fsm, Input::Remove);
        let kept: Vec<_> = fsm.kept.iter().map(|tag| tag.id[0]).collect();
        assert_eq!(kept, (1..=last).rev().collect::<Vec<_>>(), "0 forgotten");
    }

    /// The thread ends with the handles of the reader.
    #[test]
    fn reader_thread_ends_with_its_handles() -> anyhow::Result<()> {
        let (events, mut reported) = tokio::sync::mpsc::unbounded_channel();
        let reader = Reader::simulated(events)?;
        reader.place(TYPE_ST25TB, SRI512.to_vec());
        assert_eq!(reported.blocking_recv().map(|d| d.removed), Some(false));
        drop(reader);
        assert_eq!(reported.blocking_recv(), None, "the thread has ended");
        Ok(())
    }
}
