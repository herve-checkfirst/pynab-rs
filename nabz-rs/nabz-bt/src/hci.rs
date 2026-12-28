//! The few HCI packets nabz-bt needs (Bluetooth Core, volume 4, part E):
//! commands it encodes, events it decodes. Pure: tested without a chip.

use nabpresence::Address;

/// Packet types of the UART/socket framing (first byte).
const COMMAND_PACKET: u8 = 0x01;
const EVENT_PACKET: u8 = 0x04;

/// Event codes.
pub const REMOTE_NAME_REQUEST_COMPLETE: u8 = 0x07;
pub const COMMAND_COMPLETE: u8 = 0x0e;
pub const COMMAND_STATUS: u8 = 0x0f;

/// Status codes of the controller (volume 1, part F).
pub const SUCCESS: u8 = 0x00;
/// Nobody answered the page: the phone is not in range.
pub const PAGE_TIMEOUT: u8 = 0x04;

/// Write_Scan_Enable / Read_Scan_Enable: nothing (neither visible nor
/// connectable), inquiry scan (visible: answers the searches of devices
/// around), page scan (connectable: answers the calls of devices that know
/// its address).
pub const NO_SCAN: u8 = 0x00;
pub const INQUIRY_SCAN: u8 = 0x01;
pub const PAGE_SCAN: u8 = 0x02;

/// Page Scan Repetition Mode given with each request: how often the chip
/// may expect the phone to listen. R1 (0x01: at least every 1.28 s, what a
/// phone in standby does) makes the chip change its train of frequencies
/// after 1.28 s, so that both trains are tried within the call of
/// [`crate::probe::PAGE_TIMEOUT_SLOTS`] (2 s). R2 (0x02, BlueZ's default for
/// a device never seen by an inquiry) would keep the first train for
/// 2.56 s, longer than the call: the other train would never be tried.
pub const PAGE_SCAN_REPETITION: u8 = 0x01;

/// A command, with its opcode (OGF << 10 | OCF).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// Neither discoverable nor connectable with 0, connectable only with
    /// [`PAGE_SCAN`] (Write_Scan_Enable).
    WriteScanEnable(u8),
    /// What the chip scans for now (Read_Scan_Enable): its Command
    /// Complete carries it after the status.
    ReadScanEnable,
    /// How long a page lasts, in slots of 0.625 ms (Write_Page_Timeout).
    WritePageTimeout(u16),
    /// Asks a device for its name (Remote_Name_Request): it pages it first.
    RemoteNameRequest(Address),
    RemoteNameRequestCancel(Address),
}

impl Command {
    pub fn opcode(self) -> u16 {
        // OGF 0x01 (link control), 0x03 (controller and baseband).
        match self {
            Command::WriteScanEnable(_) => 0x0c1a,
            Command::ReadScanEnable => 0x0c19,
            Command::WritePageTimeout(_) => 0x0c18,
            Command::RemoteNameRequest(_) => 0x0419,
            Command::RemoteNameRequestCancel(_) => 0x041a,
        }
    }

    /// The packet: type, opcode (little endian), length, parameters.
    pub fn encode(self) -> Vec<u8> {
        let parameters: Vec<u8> = match self {
            Command::WriteScanEnable(scan) => vec![scan],
            Command::ReadScanEnable => Vec::new(),
            Command::WritePageTimeout(slots) => slots.to_le_bytes().to_vec(),
            Command::RemoteNameRequest(address) => {
                let mut parameters = address.to_wire().to_vec();
                // Repetition mode, reserved, clock offset (unknown: 0).
                parameters.extend([PAGE_SCAN_REPETITION, 0x00, 0x00, 0x00]);
                parameters
            }
            Command::RemoteNameRequestCancel(address) => address.to_wire().to_vec(),
        };
        let [low, high] = self.opcode().to_le_bytes();
        let mut packet = vec![COMMAND_PACKET, low, high];
        // At most 10 bytes of parameters: always fits.
        packet.push(u8::try_from(parameters.len()).unwrap_or(u8::MAX));
        packet.extend(parameters);
        packet
    }
}

/// An event, as far as nabz-bt cares. The name in a Remote Name Request
/// Complete is never decoded nor kept: only its status and address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// A command is done; `status` is the first return parameter (absent
    /// for a few commands), `value` the one after it (the scan of
    /// Read_Scan_Enable).
    CommandComplete {
        opcode: u16,
        status: Option<u8>,
        value: Option<u8>,
    },
    /// A command was accepted (status 0) or refused; its result comes later.
    CommandStatus {
        opcode: u16,
        status: u8,
    },
    RemoteNameComplete {
        status: u8,
        address: Address,
    },
    /// Any other event (the socket filter lets none through, normally).
    Other(u8),
}

/// Why a packet is not a valid event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecodeError {
    NotAnEvent,
    /// Shorter than its header, its announced length, or its parameters.
    Truncated,
    /// Longer than its announced length.
    TooLong,
}

impl Event {
    /// Decodes one packet as the raw socket gives it (type byte first).
    pub fn decode(packet: &[u8]) -> Result<Event, DecodeError> {
        let [kind, code, length, parameters @ ..] = packet else {
            return Err(
                if packet.first().is_some_and(|kind| *kind != EVENT_PACKET) {
                    DecodeError::NotAnEvent
                } else {
                    DecodeError::Truncated
                },
            );
        };
        if *kind != EVENT_PACKET {
            return Err(DecodeError::NotAnEvent);
        }
        match parameters.len().cmp(&usize::from(*length)) {
            std::cmp::Ordering::Less => return Err(DecodeError::Truncated),
            std::cmp::Ordering::Greater => return Err(DecodeError::TooLong),
            std::cmp::Ordering::Equal => {}
        }
        Ok(match *code {
            COMMAND_COMPLETE => {
                let [_credits, low, high, rest @ ..] = parameters else {
                    return Err(DecodeError::Truncated);
                };
                Event::CommandComplete {
                    opcode: u16::from_le_bytes([*low, *high]),
                    status: rest.first().copied(),
                    value: rest.get(1).copied(),
                }
            }
            COMMAND_STATUS => {
                let [status, _credits, low, high, ..] = parameters else {
                    return Err(DecodeError::Truncated);
                };
                Event::CommandStatus {
                    opcode: u16::from_le_bytes([*low, *high]),
                    status: *status,
                }
            }
            REMOTE_NAME_REQUEST_COMPLETE => {
                // The name (248 bytes) that follows is left alone.
                let [status, a, b, c, d, e, f, ..] = parameters else {
                    return Err(DecodeError::Truncated);
                };
                Event::RemoteNameComplete {
                    status: *status,
                    address: Address::from_wire([*a, *b, *c, *d, *e, *f]),
                }
            }
            other => Event::Other(other),
        })
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    fn phone() -> Address {
        Address::from_wire([0x01, 0xee, 0xdd, 0xcc, 0xbb, 0xaa])
    }

    #[test]
    fn encoded_commands() {
        assert_eq!(
            Command::WriteScanEnable(0).encode(),
            [0x01, 0x1a, 0x0c, 0x01, 0x00]
        );
        assert_eq!(
            Command::WriteScanEnable(PAGE_SCAN).encode(),
            [0x01, 0x1a, 0x0c, 0x01, 0x02]
        );
        assert_eq!(Command::ReadScanEnable.encode(), [0x01, 0x19, 0x0c, 0x00]);
        // 3200 slots: 2 s.
        assert_eq!(
            Command::WritePageTimeout(3200).encode(),
            [0x01, 0x18, 0x0c, 0x02, 0x80, 0x0c]
        );
        assert_eq!(
            Command::RemoteNameRequest(phone()).encode(),
            [
                0x01, 0x19, 0x04, 0x0a, 0x01, 0xee, 0xdd, 0xcc, 0xbb, 0xaa, 0x01, 0x00, 0x00, 0x00
            ]
        );
        assert_eq!(
            Command::RemoteNameRequestCancel(phone()).encode(),
            [0x01, 0x1a, 0x04, 0x06, 0x01, 0xee, 0xdd, 0xcc, 0xbb, 0xaa]
        );
    }

    /// A Remote Name Request Complete as the chip sends it: status, address,
    /// then a name padded with zeros to 248 bytes.
    pub fn name_complete(status: u8, address: Address, name: &[u8]) -> Vec<u8> {
        let mut packet = vec![EVENT_PACKET, REMOTE_NAME_REQUEST_COMPLETE, 255, status];
        packet.extend(address.to_wire());
        let mut padded = name.to_vec();
        padded.resize(248, 0);
        packet.extend(padded);
        packet
    }

    #[test]
    fn decoded_events() {
        assert_eq!(
            Event::decode(&[0x04, 0x0e, 0x04, 0x01, 0x1a, 0x0c, 0x00]),
            Ok(Event::CommandComplete {
                opcode: 0x0c1a,
                status: Some(0),
                value: None
            })
        );
        assert_eq!(
            Event::decode(&[0x04, 0x0e, 0x03, 0x01, 0x00, 0x00]),
            Ok(Event::CommandComplete {
                opcode: 0,
                status: None,
                value: None
            })
        );
        // Read_Scan_Enable: inquiry and page scan (3).
        assert_eq!(
            Event::decode(&[0x04, 0x0e, 0x05, 0x01, 0x19, 0x0c, 0x00, 0x03]),
            Ok(Event::CommandComplete {
                opcode: 0x0c19,
                status: Some(0),
                value: Some(INQUIRY_SCAN | PAGE_SCAN)
            })
        );
        assert_eq!(
            Event::decode(&[0x04, 0x0f, 0x04, 0x0c, 0x01, 0x19, 0x04]),
            Ok(Event::CommandStatus {
                opcode: 0x0419,
                status: 0x0c
            })
        );
        assert_eq!(
            Event::decode(&name_complete(SUCCESS, phone(), b"iPhone de Alice")),
            Ok(Event::RemoteNameComplete {
                status: SUCCESS,
                address: phone()
            })
        );
        assert_eq!(Event::decode(&[0x04, 0x03, 0x00]), Ok(Event::Other(0x03)));
    }

    #[test]
    fn malformed_events() {
        let complete = name_complete(PAGE_TIMEOUT, phone(), b"");
        let cases: [(&[u8], DecodeError); 9] = [
            (&[], DecodeError::Truncated),
            (&[0x04], DecodeError::Truncated),
            (&[0x04, 0x0e], DecodeError::Truncated),
            (&[0x02, 0x0e, 0x00], DecodeError::NotAnEvent),
            (&[0x01], DecodeError::NotAnEvent),
            // Announced 4 bytes, 3 there; then 2 announced, 3 there.
            (
                &[0x04, 0x0e, 0x04, 0x01, 0x1a, 0x0c],
                DecodeError::Truncated,
            ),
            (&[0x04, 0x0e, 0x02, 0x01, 0x1a, 0x0c], DecodeError::TooLong),
            // Consistent length, too short for the event.
            (&[0x04, 0x0f, 0x02, 0x00, 0x01], DecodeError::Truncated),
            (&complete[..complete.len() - 1], DecodeError::Truncated),
        ];
        for (packet, error) in cases {
            assert_eq!(Event::decode(packet), Err(error), "{packet:02x?}");
        }
        // A name event cut to its address, its length saying so: decoded.
        let short = [0x04, 0x07, 0x07, 0x04, 0x01, 0xee, 0xdd, 0xcc, 0xbb, 0xaa];
        assert_eq!(
            Event::decode(&short),
            Ok(Event::RemoteNameComplete {
                status: PAGE_TIMEOUT,
                address: phone()
            })
        );
        assert_eq!(
            Event::decode(&[0x04, 0x07, 0x06, 0x04, 0x01, 0xee, 0xdd, 0xcc, 0xbb]),
            Err(DecodeError::Truncated)
        );
    }
}
