//! Data of the Nabaztag tags: the 36 bytes of the application (both tag
//! types), and the NDEF/TLV layout of the T2T tags (pynab:
//! nabd/rfid_nfc_dev.py, pynfcdev: nfcdev/t2t.py).
//!
//! Nabaztag data: [app, picture, 'b', 'N'] then up to 32 bytes of
//! application data, ended by 0xFF and padded with 0xFF to 4 bytes. ST25TB
//! tags store it raw from block 7; T2T tags in an NDEF record of external
//! type "tagtagtag.fr:z".

/// Signature, stored reversed after app and picture.
const SIGNATURE: &[u8; 2] = b"Nb";
pub const NABAZTAG_TYPE: &[u8] = b"tagtagtag.fr:z";
pub const TNF_EXTERNAL: u8 = 4;
/// Application data, at most.
pub const DATA_LENGTH: usize = 32;

/// Data of a Nabaztag tag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagData {
    pub app: u8,
    pub picture: u8,
    /// Up to 32 bytes (0xFF after the end).
    pub data: Vec<u8>,
}

impl TagData {
    pub fn encode(picture: u8, app: u8, data: Option<&[u8]>) -> Vec<u8> {
        let mut encoded = vec![app, picture, SIGNATURE[1], SIGNATURE[0]];
        match data.filter(|data| !data.is_empty()) {
            Some(data) => {
                encoded.extend_from_slice(data);
                if data.len() < DATA_LENGTH {
                    encoded.push(0xFF);
                }
                while encoded.len() % 4 != 0 {
                    encoded.push(0xFF);
                }
            }
            None => encoded.extend_from_slice(&[0xFF; 4]),
        }
        encoded
    }

    /// Decodes bytes written by `encode` (signature not checked).
    pub fn decode(bytes: &[u8]) -> Option<TagData> {
        let header = bytes.get(..4)?;
        let data = bytes
            .get(4..bytes.len().min(4 + DATA_LENGTH))
            .unwrap_or_default();
        Some(TagData {
            app: header[0],
            picture: header[1],
            data: data.to_vec(),
        })
    }

    /// Is this the start of Nabaztag data (signature)?
    pub fn is_signed(bytes: &[u8]) -> bool {
        bytes.get(2) == Some(&SIGNATURE[1]) && bytes.get(3) == Some(&SIGNATURE[0])
    }

    /// Application data as text: up to the first 0xFF.
    pub fn text(&self) -> String {
        let end = self
            .data
            .iter()
            .position(|byte| *byte == 0xFF)
            .unwrap_or(self.data.len());
        String::from_utf8_lossy(&self.data[..end]).into_owned()
    }
}

/// An NDEF record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub tnf: u8,
    pub kind: Vec<u8>,
    pub id: Vec<u8>,
    pub payload: Vec<u8>,
}

const MB: u8 = 0x80;
const ME: u8 = 0x40;
const SR: u8 = 0x10;
const IL: u8 = 0x08;

/// Parses an NDEF message; None if it is malformed.
pub fn parse_message(mut bytes: &[u8]) -> Option<Vec<Record>> {
    let mut records = Vec::new();
    loop {
        let (&header, rest) = bytes.split_first()?;
        let (&type_length, mut rest) = rest.split_first()?;
        let payload_length = if header & SR != 0 {
            let (&length, after) = rest.split_first()?;
            rest = after;
            usize::from(length)
        } else {
            let (length, after) = rest.split_at_checked(4)?;
            rest = after;
            usize::try_from(u32::from_be_bytes(length.try_into().ok()?)).ok()?
        };
        let id_length = if header & IL != 0 {
            let (&length, after) = rest.split_first()?;
            rest = after;
            usize::from(length)
        } else {
            0
        };
        let (kind, rest) = rest.split_at_checked(usize::from(type_length))?;
        let (id, rest) = rest.split_at_checked(id_length)?;
        let (payload, rest) = rest.split_at_checked(payload_length)?;
        records.push(Record {
            tnf: header & 0x07,
            kind: kind.to_vec(),
            id: id.to_vec(),
            payload: payload.to_vec(),
        });
        bytes = rest;
        if header & ME != 0 {
            return Some(records);
        }
    }
}

/// A message of one record (what pynab writes).
pub fn encode_record(record: &Record) -> Vec<u8> {
    let short = record.payload.len() < 256;
    let mut header = MB | ME | (record.tnf & 0x07);
    if short {
        header |= SR;
    }
    if !record.id.is_empty() {
        header |= IL;
    }
    // The lengths fit: types and ids come from this program, payloads are
    // Nabaztag data (36 bytes).
    let mut bytes = vec![header, u8::try_from(record.kind.len()).unwrap_or(u8::MAX)];
    if short {
        bytes.push(u8::try_from(record.payload.len()).unwrap_or(u8::MAX));
    } else {
        bytes.extend_from_slice(
            &u32::try_from(record.payload.len())
                .unwrap_or(u32::MAX)
                .to_be_bytes(),
        );
    }
    if !record.id.is_empty() {
        bytes.push(u8::try_from(record.id.len()).unwrap_or(u8::MAX));
    }
    bytes.extend_from_slice(&record.kind);
    bytes.extend_from_slice(&record.id);
    bytes.extend_from_slice(&record.payload);
    bytes
}

/// A TLV block of the data area of a T2T tag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tlv {
    Null,
    /// An NDEF message (empty: no message).
    Ndef(Vec<u8>),
    Terminator,
    Other(u8, Vec<u8>),
}

const TLV_NULL: u8 = 0x00;
const TLV_NDEF: u8 = 0x03;
const TLV_TERMINATOR: u8 = 0xFE;

/// TLV blocks up to the terminator (included); a truncated block ends the
/// list.
pub fn parse_tlvs(mut data: &[u8]) -> Vec<Tlv> {
    let mut blocks = Vec::new();
    while let Some((&kind, rest)) = data.split_first() {
        match kind {
            TLV_NULL => {
                blocks.push(Tlv::Null);
                data = rest;
                continue;
            }
            TLV_TERMINATOR => {
                blocks.push(Tlv::Terminator);
                break;
            }
            _ => {}
        }
        let Some((&length, mut rest)) = rest.split_first() else {
            break;
        };
        let mut length = usize::from(length);
        if length == 0xFF {
            let Some((long, after)) = rest.split_at_checked(2) else {
                break;
            };
            length = usize::from(u16::from_be_bytes([long[0], long[1]]));
            rest = after;
        }
        let Some((value, after)) = rest.split_at_checked(length) else {
            break;
        };
        blocks.push(if kind == TLV_NDEF {
            Tlv::Ndef(value.to_vec())
        } else {
            Tlv::Other(kind, value.to_vec())
        });
        data = after;
    }
    blocks
}

fn encode_tlv(block: &Tlv) -> Vec<u8> {
    let (kind, value) = match block {
        Tlv::Null => return vec![TLV_NULL],
        Tlv::Terminator => return vec![TLV_TERMINATOR],
        Tlv::Ndef(value) => (TLV_NDEF, value),
        Tlv::Other(kind, value) => (*kind, value),
    };
    let mut bytes = vec![kind];
    match u8::try_from(value.len()) {
        Ok(length) if length < 0xFF => bytes.push(length),
        _ => {
            bytes.push(0xFF);
            bytes.extend_from_slice(&u16::try_from(value.len()).unwrap_or(u16::MAX).to_be_bytes());
        }
    }
    bytes.extend_from_slice(value);
    bytes
}

/// NDEF messages of a data area (None: an empty NDEF block).
pub fn messages(area: &[u8]) -> Vec<Option<Vec<Record>>> {
    parse_tlvs(area)
        .into_iter()
        .filter_map(|block| match block {
            Tlv::Ndef(bytes) if bytes.is_empty() => Some(None),
            Tlv::Ndef(bytes) => Some(parse_message(&bytes)),
            _ => None,
        })
        .collect()
}

/// The data area with `message` in place of the NDEF messages, same
/// length; None if it does not fit. The trailing Null blocks (the zeros
/// after the data, on a tag written without terminator) are dropped.
pub fn replace_message(area: &[u8], message: &[u8]) -> Option<Vec<u8>> {
    let mut inserted = false;
    let mut blocks = Vec::new();
    for block in parse_tlvs(area) {
        match block {
            Tlv::Ndef(_) => {
                if !inserted {
                    blocks.push(Tlv::Ndef(message.to_vec()));
                    inserted = true;
                }
            }
            Tlv::Terminator => break,
            other => blocks.push(other),
        }
    }
    while blocks.last() == Some(&Tlv::Null) {
        blocks.pop();
    }
    if !inserted {
        blocks.push(Tlv::Ndef(message.to_vec()));
    }
    blocks.push(Tlv::Terminator);
    let mut bytes: Vec<u8> = blocks.iter().flat_map(encode_tlv).collect();
    if bytes.len() > area.len() {
        return None;
    }
    bytes.resize(area.len(), 0);
    Some(bytes)
}

/// The blocks to write to go from `old` to `new` (same length, from block
/// `first`): first block number and bytes; nothing if they are equal.
pub fn changed_blocks(old: &[u8], new: &[u8], first: u8) -> Option<(u8, Vec<u8>)> {
    let old: Vec<&[u8]> = old.chunks(4).collect();
    let new: Vec<&[u8]> = new.chunks(4).collect();
    let start = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    if start == new.len() {
        return None;
    }
    let end = new.len()
        - old
            .iter()
            .rev()
            .zip(new.iter().rev())
            .take_while(|(a, b)| a == b)
            .count();
    let block = u8::try_from(usize::from(first) + start).ok()?;
    Some((block, new[start..end].concat()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tag_data_round_trip() {
        let encoded = TagData::encode(3, 12, Some(b"radio"));
        assert_eq!(
            encoded,
            [
                12, 3, b'b', b'N', b'r', b'a', b'd', b'i', b'o', 0xFF, 0xFF, 0xFF
            ]
        );
        assert!(TagData::is_signed(&encoded));
        let decoded = TagData::decode(&encoded);
        assert_eq!(
            decoded.as_ref().map(TagData::text).as_deref(),
            Some("radio")
        );
        assert_eq!(decoded.map(|d| (d.app, d.picture)), Some((12, 3)));
        assert_eq!(
            TagData::encode(0, 255, None),
            [255, 0, b'b', b'N', 0xFF, 0xFF, 0xFF, 0xFF]
        );
        // 32 bytes: no end marker, already aligned.
        assert_eq!(TagData::encode(0, 1, Some(&[b'x'; 32])).len(), 36);
    }

    #[test]
    fn record_round_trip() {
        let record = Record {
            tnf: TNF_EXTERNAL,
            kind: NABAZTAG_TYPE.to_vec(),
            id: Vec::new(),
            payload: vec![1, 2, 3],
        };
        let bytes = encode_record(&record);
        assert_eq!(bytes[..3], [0xD4, 14, 3]);
        assert_eq!(parse_message(&bytes), Some(vec![record]));
        assert_eq!(parse_message(&bytes[..bytes.len() - 1]), None);
    }

    #[test]
    fn written_tag_is_read_back() {
        // A blank NTAG213 area: empty NDEF, terminator, zeros (144 bytes).
        let mut area = vec![0x03, 0x00, 0xFE];
        area.resize(144, 0);
        assert_eq!(messages(&area), vec![None]);
        let payload = TagData::encode(0, 12, Some(b"DATA_IN_LOCAL_DB"));
        let record = Record {
            tnf: TNF_EXTERNAL,
            kind: NABAZTAG_TYPE.to_vec(),
            id: Vec::new(),
            payload: payload.clone(),
        };
        let new = replace_message(&area, &encode_record(&record));
        let read = new.as_deref().map(messages);
        assert_eq!(read, Some(vec![Some(vec![record])]));
        let changed = new.as_deref().and_then(|new| changed_blocks(&area, new, 4));
        // Starts at block 4, stops before the untouched zeros.
        assert_eq!(changed.as_ref().map(|(block, _)| *block), Some(4));
        assert!(changed.is_some_and(|(_, bytes)| bytes.len() % 4 == 0 && bytes.len() < 60));
    }

    #[test]
    fn foreign_blocks_are_kept_and_room_is_checked() {
        let mut area = vec![0x01, 0x03, 0xA0, 0x10, 0x44, 0x03, 0x00, 0xFE];
        area.resize(48, 0);
        let new = replace_message(&area, &[0xD0, 0, 0]).unwrap_or_default();
        assert_eq!(
            new[..12],
            [
                0x01, 0x03, 0xA0, 0x10, 0x44, 0x03, 0x03, 0xD0, 0, 0, 0xFE, 0
            ]
        );
        assert_eq!(replace_message(&area, &[0; 60]), None);
        assert_eq!(changed_blocks(&area, &area, 4), None);
    }

    #[test]
    fn remplacement_sans_terminateur() {
        // A message of 5 bytes, then zeros up to the end: no terminator.
        let mut area = vec![0x03, 0x05, 1, 2, 3, 4, 5];
        area.resize(48, 0);
        let message = [0xAA; 12];
        let new = replace_message(&area, &message);
        let mut expected = vec![0x03, 12];
        expected.extend_from_slice(&message);
        expected.push(0xFE);
        expected.resize(48, 0);
        assert_eq!(new, Some(expected));
        // Null blocks between other blocks are kept.
        let mut padded = vec![0x01, 0x01, 0xA0, 0x00, 0x03, 0x00, 0xFE];
        padded.resize(16, 0);
        let new = replace_message(&padded, &[0xD0, 0, 0]).unwrap_or_default();
        assert_eq!(
            new[..10],
            [0x01, 0x01, 0xA0, 0x00, 0x03, 0x03, 0xD0, 0, 0, 0xFE]
        );
    }

    #[test]
    fn long_tlv_length() {
        let mut bytes = vec![0x03, 0xFF, 0x01, 0x00];
        bytes.extend_from_slice(&[0xAA; 256]);
        bytes.push(0xFE);
        assert_eq!(
            parse_tlvs(&bytes),
            vec![Tlv::Ndef(vec![0xAA; 256]), Tlv::Terminator]
        );
        assert_eq!(encode_tlv(&Tlv::Ndef(vec![0xAA; 256])), bytes[..260]);
    }
}
