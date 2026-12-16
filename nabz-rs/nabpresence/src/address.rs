//! A Bluetooth address (BD_ADDR), as phones show it: six bytes in
//! hexadecimal separated by colons, most significant first
//! (`00:11:22:33:44:55`).
//!
//! Two readings: [`FromStr`] is strict (the written form only: the table,
//! the protocol of nabz-bt); [`Address::from_typed`] is tolerant, for what a
//! person types in the card (spaces, dots, dashes or no separator at all).

use std::fmt;
use std::str::FromStr;

use crate::settings::format_character;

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

/// The longest text [`Address::from_typed`] reads, in characters (as the
/// `maxlength` of the field counts them): room for the separators of
/// `AA : BB : CC : DD : EE : FF` and spaces around.
pub const TYPED_MAX_LENGTH: usize = 40;

/// Hexadecimal digits of an address.
const DIGITS: usize = 12;

/// Why a typed text is not an address, to tell the person what to fix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Typo {
    /// Not twelve hexadecimal digits (how many there are, at most
    /// [`TYPED_MAX_LENGTH`]).
    Digits(usize),
    /// A visible character that is neither a hexadecimal digit nor a
    /// separator (a letter O for a zero, a G…), or a control character (to
    /// show by its code: it has no glyph).
    Character(char),
    /// A separator inside a pair of digits (`0:011:…`), or more than
    /// [`TYPED_MAX_LENGTH`] characters.
    Shape,
    /// All zeros or all ones: not a device.
    NotADevice,
}

/// A separator a phone or a person may write between the digits: `:`, `-`,
/// `.`, or a space (a non-breaking one too, from a copy).
fn separator(character: char) -> bool {
    matches!(character, ':' | '-' | '.') || character.is_whitespace()
}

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

    /// From what a person typed: spaces around, either case, the digits in
    /// groups of an even length separated by `:`, `-`, `.` or spaces
    /// (several in a row too, before the first group too), or not separated
    /// at all. A separator is only accepted between two pairs: inside one,
    /// it hides a digit typed twice or forgotten. The invisible format
    /// characters a copy brings along (direction marks, zero width spaces:
    /// Unicode category Cf) are ignored wherever they are. At most
    /// [`TYPED_MAX_LENGTH`] characters once trimmed.
    pub fn from_typed(text: &str) -> Result<Address, Typo> {
        let text = text.trim_matches(|c: char| c.is_whitespace() || format_character(c));
        if text.chars().count() > TYPED_MAX_LENGTH {
            return Err(Typo::Shape);
        }
        let mut bytes = [0u8; 6];
        let mut digits = 0usize;
        for character in text.chars() {
            if let Some(nibble) = character.to_digit(16) {
                // Past the twelfth digit, only counted (Typo::Digits).
                if let Some(byte) = bytes.get_mut(digits / 2) {
                    // A hexadecimal digit is below 16: the conversion never fails.
                    *byte = (*byte << 4) | u8::try_from(nibble).unwrap_or_default();
                }
                digits += 1;
            } else if format_character(character) {
                continue;
            } else if !separator(character) {
                return Err(Typo::Character(character));
            } else if digits % 2 == 1 {
                return Err(Typo::Shape);
            }
        }
        if digits != DIGITS {
            return Err(Typo::Digits(digits));
        }
        Address::new(bytes).map_err(|InvalidAddress| Typo::NotADevice)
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
    fn typed_addresses() {
        for typed in [
            "00:11:22:33:44:55",
            "00-11-22-33-44-55",
            "00.11.22.33.44.55",
            "00 11 22 33 44 55",
            "001122334455",
            "0011.2233.4455",
            "001122-334455",
            "00:11-22.33 44:55",
            "00 : 11 : 22 : 33 : 44 : 55",
            "  00:11:22:33:44:55\t",
            "00\u{a0}11\u{a0}22\u{a0}33\u{a0}44\u{a0}55",
            // Invisible format characters of a copy: ignored, even inside a pair.
            "\u{200E}00:11:22:33:44:55\u{200E}",
            "00:11\u{200B}:22:33:44:55",
            "\u{FEFF}001122334455",
            "0\u{2060}0:11:22:33:44:55",
            "00:11:22:33:44:55\u{202C}",
        ] {
            assert_eq!(
                Address::from_typed(typed).map(|a| a.to_string()),
                Ok("00:11:22:33:44:55".to_owned()),
                "{typed:?}"
            );
        }
        assert_eq!(
            Address::from_typed("aa:bb:cc:dd:ee:0f").map(|a| a.to_string()),
            Ok("AA:BB:CC:DD:EE:0F".to_owned())
        );
        assert_eq!(
            Address::from_typed("aAbBcCdDeE0f").map(|a| a.to_string()),
            Ok("AA:BB:CC:DD:EE:0F".to_owned())
        );
    }

    #[test]
    fn typed_addresses_refused() {
        for (typed, typo) in [
            ("", Typo::Digits(0)),
            ("   ", Typo::Digits(0)),
            (":::", Typo::Digits(0)),
            ("00:11:22:33:44", Typo::Digits(10)),
            ("00112233445", Typo::Digits(11)),
            ("0011223344556", Typo::Digits(13)),
            ("00:11:22:33:44:55:66", Typo::Digits(14)),
            ("00:11:22:33:44:5G", Typo::Character('G')),
            ("OO:11:22:33:44:55", Typo::Character('O')),
            ("00:11:22:33:44:55;", Typo::Character(';')),
            ("00_11_22_33_44_55", Typo::Character('_')),
            ("é0:11:22:33:44:55", Typo::Character('é')),
            ("٣0:11:22:33:44:55", Typo::Character('٣')),
            ("00:11:22:33:44:55\n00", Typo::Digits(14)),
            ("0:011:22:33:44:55", Typo::Shape),
            ("00:11:22:33:4:455", Typo::Shape),
            ("00:00:00:00:00:00", Typo::NotADevice),
            ("ffffffffffff", Typo::NotADevice),
        ] {
            assert_eq!(Address::from_typed(typed), Err(typo), "{typed:?}");
        }
        // Too long to be read, even made of separators only.
        let long = format!("00:11:22:33:44:55{}", " ".repeat(TYPED_MAX_LENGTH));
        assert!(
            Address::from_typed(&long).is_ok(),
            "spaces around are trimmed"
        );
        let long = format!("00{}11:22:33:44:55", " ".repeat(TYPED_MAX_LENGTH));
        assert_eq!(Address::from_typed(&long), Err(Typo::Shape));
        assert!("00 : 11 : 22 : 33 : 44 : 55".len() <= TYPED_MAX_LENGTH);
        // Counted in characters, as the field counts them: non-breaking
        // spaces (two bytes each) up to the bound are read.
        let spaced = "00\u{a0}\u{a0}\u{a0}11\u{a0}\u{a0}\u{a0}22\u{a0}\u{a0}\u{a0}33\u{a0}\u{a0}\u{a0}44\u{a0}\u{a0}\u{a0}55";
        assert!(spaced.len() > TYPED_MAX_LENGTH);
        assert!(spaced.chars().count() <= TYPED_MAX_LENGTH);
        assert!(Address::from_typed(spaced).is_ok());
        let longest = format!("00{}11:22:33:44:55", " ".repeat(TYPED_MAX_LENGTH - 17 + 1));
        assert_eq!(longest.chars().count(), TYPED_MAX_LENGTH);
        assert!(Address::from_typed(&longest).is_ok());
        let longer = format!("00{}11:22:33:44:55", " ".repeat(TYPED_MAX_LENGTH - 17 + 2));
        assert_eq!(Address::from_typed(&longer), Err(Typo::Shape));
        // A control character is refused (not invisible: the card shows its code).
        assert_eq!(
            Address::from_typed("00:11:22:33:44:5\u{1}5"),
            Err(Typo::Character('\u{1}'))
        );
    }

    #[test]
    fn wire_order_both_ways() {
        let wire = [0x01, 0xee, 0xdd, 0xcc, 0xbb, 0xaa];
        assert_eq!(Address::from_wire(wire).to_string(), "AA:BB:CC:DD:EE:01");
        assert_eq!(Address::from_wire(wire).to_wire(), wire);
    }
}
