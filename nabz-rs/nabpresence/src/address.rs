//! A Bluetooth address (BD_ADDR), as phones show it: six bytes in
//! hexadecimal separated by colons, most significant first
//! (`00:11:22:33:44:55`).

use std::fmt;
use std::str::FromStr;

/// A checked address: never all zeros nor all ones (not a device).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Address([u8; 6]);

/// Why a text is not an address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidAddress;

impl fmt::Display for InvalidAddress {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("not a Bluetooth address (six hexadecimal bytes: 00:11:22:33:44:55)")
    }
}

impl std::error::Error for InvalidAddress {}

/// Length of the written form, `XX:XX:XX:XX:XX:XX`.
pub const TEXT_LENGTH: usize = 17;

impl Address {
    /// From the bytes as written, most significant first.
    pub fn new(bytes: [u8; 6]) -> Result<Address, InvalidAddress> {
        if bytes == [0; 6] || bytes == [0xff; 6] {
            return Err(InvalidAddress);
        }
        Ok(Address(bytes))
    }

    /// The bytes in the order of HCI packets: least significant first.
    pub fn to_wire(self) -> [u8; 6] {
        let mut wire = self.0;
        wire.reverse();
        wire
    }

    /// From the order of HCI packets (any value: an event is only compared).
    pub fn from_wire(mut wire: [u8; 6]) -> Address {
        wire.reverse();
        Address(wire)
    }
}

impl FromStr for Address {
    type Err = InvalidAddress;

    /// Exactly six pairs of hexadecimal digits (either case) separated by
    /// `:`; nothing around, no other separator.
    fn from_str(text: &str) -> Result<Address, InvalidAddress> {
        if text.len() != TEXT_LENGTH {
            return Err(InvalidAddress);
        }
        let mut bytes = [0u8; 6];
        for (index, byte) in bytes.iter_mut().enumerate() {
            let at = index * 3;
            // None off a character boundary (a non-ASCII character).
            let pair = text.get(at..at + 2).ok_or(InvalidAddress)?;
            if !pair.bytes().all(|digit| digit.is_ascii_hexdigit()) {
                return Err(InvalidAddress);
            }
            *byte = u8::from_str_radix(pair, 16).map_err(|_| InvalidAddress)?;
            if index < 5 && text.as_bytes().get(at + 2) != Some(&b':') {
                return Err(InvalidAddress);
            }
        }
        Address::new(bytes)
    }
}

impl fmt::Display for Address {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [a, b, c, d, e, f] = self.0;
        write!(formatter, "{a:02X}:{b:02X}:{c:02X}:{d:02X}:{e:02X}:{f:02X}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn written_addresses() {
        let address: Result<Address, _> = "aa:bb:cc:dd:ee:01".parse();
        assert_eq!(
            address.map(|a| a.to_string()),
            Ok("AA:BB:CC:DD:EE:01".to_owned())
        );
        assert_eq!(
            "00:11:22:33:44:55".parse::<Address>().map(Address::to_wire),
            Ok([0x55, 0x44, 0x33, 0x22, 0x11, 0x00])
        );
    }

    #[test]
    fn refused_addresses() {
        for text in [
            "",
            "00:11:22:33:44",
            "00:11:22:33:44:5",
            "00:11:22:33:44:555",
            "00-11-22-33-44-55",
            "00:11:22:33:44:55 ",
            " 00:11:22:33:44:55",
            "00:11:22:33:44:5G",
            "0011:22:33:44:55:",
            "00:11:22:33:4:455",
            "+0:11:22:33:44:55",
            "00:00:00:00:00:00",
            "ff:ff:ff:ff:ff:ff",
            "00:11:22:33:44:55\n",
            "é0:11:22:33:44:5",
        ] {
            assert_eq!(text.parse::<Address>(), Err(InvalidAddress), "{text:?}");
        }
    }

    #[test]
    fn wire_order_both_ways() {
        let wire = [0x01, 0xee, 0xdd, 0xcc, 0xbb, 0xaa];
        assert_eq!(Address::from_wire(wire).to_string(), "AA:BB:CC:DD:EE:01");
        assert_eq!(Address::from_wire(wire).to_wire(), wire);
    }
}
