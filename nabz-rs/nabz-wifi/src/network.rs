//! What nabz-wifi needs from NetworkManager, behind a trait (`Network`):
//! the D-Bus implementation is in `nm.rs`, a fake one in the tests of
//! `machine.rs`. The types and the pure rules (which networks to show, which
//! connections to try, what a failure means) are here.

use std::fmt;
use std::time::Duration;

use anyhow::Result;

use crate::config::SSID_MAX;

/// A network name: 1 to 32 bytes, not necessarily UTF-8. It comes from the
/// air or from the portal: never trusted (see `display`).
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Ssid(Vec<u8>);

impl Ssid {
    /// None if empty or longer than 32 bytes.
    pub fn new(bytes: Vec<u8>) -> Option<Ssid> {
        (1..=SSID_MAX).contains(&bytes.len()).then_some(Ssid(bytes))
    }

    /// The bytes, as on the air.
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// For people: invalid UTF-8 and control characters become U+FFFD. HTML
    /// escaping is still needed (the templates do it).
    pub fn display(&self) -> String {
        String::from_utf8_lossy(&self.0)
            .chars()
            .map(|c| if c.is_control() { '\u{FFFD}' } else { c })
            .collect()
    }

    /// Hexadecimal, for the forms of the portal: any bytes go through.
    pub fn to_hex(&self) -> String {
        self.0.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    /// The reverse of `to_hex`; None for anything else.
    pub fn from_hex(text: &str) -> Option<Ssid> {
        if !text.len().is_multiple_of(2) || !text.is_ascii() {
            return None;
        }
        let bytes = (0..text.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok())
            .collect::<Option<Vec<u8>>>()?;
        Ssid::new(bytes)
    }
}

impl fmt::Debug for Ssid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self.display())
    }
}

impl fmt::Display for Ssid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.display())
    }
}

/// A WPA passphrase (8 to 63 printable ASCII characters) or a raw key (64
/// hexadecimal digits). Never logged.
#[derive(Clone, PartialEq, Eq)]
pub struct Psk(String);

impl Psk {
    /// Checks the rules of WPA-PSK.
    pub fn parse(text: &str) -> Result<Psk, PskError> {
        let hex_key = text.len() == 64 && text.chars().all(|c| c.is_ascii_hexdigit());
        if hex_key {
            return Ok(Psk(text.to_owned()));
        }
        if !text.chars().all(|c| matches!(c, ' '..='~')) {
            return Err(PskError::InvalidCharacters);
        }
        match text.len() {
            0..8 => Err(PskError::TooShort),
            8..=63 => Ok(Psk(text.to_owned())),
            _ => Err(PskError::TooLong),
        }
    }

    /// For NetworkManager only.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Psk {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Psk(…)")
    }
}

/// Why a password is not a valid WPA-PSK.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PskError {
    TooShort,
    TooLong,
    InvalidCharacters,
}

impl fmt::Display for PskError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            PskError::TooShort => "fewer than 8 characters",
            PskError::TooLong => "more than 63 characters (and not 64 hexadecimal digits)",
            PskError::InvalidCharacters => "characters other than printable ASCII",
        })
    }
}

impl std::error::Error for PskError {}

/// A network seen by a scan ("access point" and "hotspot" are kept for the
/// access point of the rabbit).
#[derive(Debug, Clone, PartialEq)]
pub struct VisibleNetwork {
    pub ssid: Ssid,
    /// 0 to 100.
    pub strength: u8,
    /// WEP, WPA or WPA2/3: a password is needed.
    pub secured: bool,
}

/// A Wi-Fi client connection known to NetworkManager.
#[derive(Debug, Clone, PartialEq)]
pub struct Known {
    /// D-Bus object path of the connection.
    pub path: zbus::zvariant::OwnedObjectPath,
    /// Its name in NetworkManager (`connection.id`).
    pub id: String,
    pub ssid: Ssid,
    /// Last successful activation (seconds since 1970), 0 if never.
    pub timestamp: u64,
    /// Hidden network: tried even when no scan sees it.
    pub hidden: bool,
}

/// What the Wi-Fi device is doing.
#[derive(Debug, Clone, PartialEq)]
pub enum WifiStatus {
    /// Connected as a client to this network.
    Client(Ssid),
    /// An access point is up (ours, or a leftover of comitup).
    AccessPoint,
    /// Neither: nothing, or NetworkManager connecting or disconnecting.
    Disconnected,
}

impl fmt::Display for WifiStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WifiStatus::Client(ssid) => write!(f, "client of {ssid}"),
            WifiStatus::AccessPoint => f.write_str("access point"),
            WifiStatus::Disconnected => f.write_str("not connected"),
        }
    }
}

/// The end of an activation.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// Up on the device.
    Activated,
    Failed(Failure),
}

/// Why an activation failed, from the reason given by NetworkManager.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    WrongPassword,
    NotFound,
    NoAddress,
    Timeout,
    /// Activated, but NetworkManager put another connection on the device.
    Replaced,
    Other(u32),
    /// NetworkManager did not answer, or answered with an error.
    Internal,
}

impl Failure {
    /// From an `NMDeviceStateReason` (NetworkManager 1.30,
    /// `nm-dbus-interface.h`).
    pub fn from_reason(reason: u32) -> Failure {
        match reason {
            // NO_SECRETS, SUPPLICANT_DISCONNECT (the 4-way handshake failed),
            // SUPPLICANT_CONFIG_FAILED.
            7..=9 => Failure::WrongPassword,
            // SSID_NOT_FOUND.
            53 => Failure::NotFound,
            // IP_CONFIG_UNAVAILABLE, IP_CONFIG_EXPIRED, DHCP_*.
            5 | 6 | 15..=17 => Failure::NoAddress,
            // SUPPLICANT_TIMEOUT.
            11 => Failure::Timeout,
            other => Failure::Other(other),
        }
    }
}

/// The new connection asked for on the portal.
#[derive(Debug, Clone, PartialEq)]
pub struct ClientProfile {
    /// The network to join.
    pub ssid: Ssid,
    /// None: open network.
    pub psk: Option<Psk>,
    /// Typed by hand: NetworkManager must probe for it.
    pub hidden: bool,
}

/// The access point of the rabbit.
#[derive(Debug, Clone, PartialEq)]
pub struct HotspotProfile {
    /// `Nabaztag-<nnn>`.
    pub ssid: Ssid,
    /// None: open, as comitup on the rabbit.
    pub psk: Option<Psk>,
}

/// NetworkManager, as nabz-wifi uses it. Only the connection the portal
/// creates (once it failed) and the access point of nabz-wifi are ever
/// deleted; the other connections are only activated.
pub trait Network {
    /// What the Wi-Fi device does.
    async fn status(&self) -> Result<WifiStatus>;
    /// Scans (as far as the device allows) and lists what it sees.
    async fn scan(&self) -> Result<Vec<VisibleNetwork>>;
    /// The Wi-Fi client connections (mode infrastructure).
    async fn known(&self) -> Result<Vec<Known>>;
    /// Activates a known connection, waiting at most `wait`.
    async fn activate(&self, known: &Known, wait: Duration) -> Result<Outcome>;
    /// Activates the network given on the portal: the known connection of
    /// that network updated in memory (else a new one, in memory); saved to
    /// disk on success; on failure, the known connection put back as it was,
    /// the new one deleted.
    async fn join(&self, profile: &ClientProfile, wait: Duration) -> Result<Outcome>;
    /// (Re)creates the access point of nabz-wifi, in memory, and activates it.
    async fn start_hotspot(&self, profile: &HotspotProfile, wait: Duration) -> Result<Outcome>;
    /// Deactivates the access point of the device, up or starting, if any.
    async fn stop_hotspot(&self) -> Result<()>;
    /// Undoes a join that did not end (nabz-wifi stopping in the middle of
    /// it), as a failed one.
    async fn forget_join(&self);
}

/// What the portal shows: one line per name (the strongest), our own
/// access point and hidden networks left out, strongest first.
pub fn visible(scan: Vec<VisibleNetwork>, own: &Ssid) -> Vec<VisibleNetwork> {
    let mut networks: Vec<VisibleNetwork> = Vec::new();
    for network in scan {
        let ssid = network.ssid.as_bytes();
        if network.ssid == *own || ssid.iter().all(|&byte| byte == 0) {
            continue;
        }
        match networks.iter_mut().find(|seen| seen.ssid == network.ssid) {
            Some(seen) if seen.strength < network.strength => *seen = network,
            Some(_) => {}
            None => networks.push(network),
        }
    }
    networks.sort_by_key(|network| std::cmp::Reverse(network.strength));
    networks
}

/// The known connections worth trying, most recently used first: those
/// whose network is in sight, and the hidden ones. Without a scan (it
/// failed), all of them.
pub fn candidates(known: &[Known], visible: Option<&[VisibleNetwork]>) -> Vec<Known> {
    let mut list: Vec<Known> = known
        .iter()
        .filter(|k| match visible {
            None => true,
            Some(seen) => k.hidden || seen.iter().any(|network| network.ssid == k.ssid),
        })
        .cloned()
        .collect();
    list.sort_by_key(|k| std::cmp::Reverse(k.timestamp));
    list
}

/// Device states of NetworkManager (`NMDeviceState`).
pub mod device_state {
    pub const UNMANAGED: u32 = 10;
    pub const UNAVAILABLE: u32 = 20;
    pub const DISCONNECTED: u32 = 30;
    pub const PREPARE: u32 = 40;
    pub const SECONDARIES: u32 = 90;
    pub const ACTIVATED: u32 = 100;
    pub const DEACTIVATING: u32 = 110;
    pub const FAILED: u32 = 120;
}

/// Follows the `StateChanged` signals of the device during an activation.
/// A disconnection only counts once the activation has started: the device
/// first leaves its previous connection (the access point, for instance).
#[derive(Debug, Default)]
pub struct Attempt {
    started: bool,
}

impl Attempt {
    /// A `StateChanged` of the device: the outcome once the activation ended.
    pub fn on_state(&mut self, state: u32, reason: u32) -> Option<Outcome> {
        use device_state::*;
        match state {
            PREPARE..=SECONDARIES => {
                self.started = true;
                None
            }
            ACTIVATED if self.started => Some(Outcome::Activated),
            // Before the start: the end of the previous connection.
            UNMANAGED | UNAVAILABLE | DISCONNECTED | FAILED if self.started => {
                Some(Outcome::Failed(Failure::from_reason(reason)))
            }
            _ => None,
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn ssid(name: &str) -> Ssid {
        Ssid(name.as_bytes().to_vec())
    }

    pub fn network(name: &str, strength: u8, secured: bool) -> VisibleNetwork {
        VisibleNetwork {
            ssid: ssid(name),
            strength,
            secured,
        }
    }

    pub fn known(name: &str, timestamp: u64, hidden: bool) -> Known {
        let path: String = name
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        Known {
            path: zbus::zvariant::ObjectPath::from_string_unchecked(format!("/c/{path}")).into(),
            id: name.to_owned(),
            ssid: ssid(name),
            timestamp,
            hidden,
        }
    }

    #[test]
    fn ssids() {
        assert!(Ssid::new(vec![]).is_none());
        assert!(Ssid::new(vec![b'a'; 33]).is_none());
        assert!(Ssid::new(vec![b'a'; 32]).is_some());
        let odd = Ssid(vec![0xff, b'\n', b'a', 0xc3, 0xa9]);
        assert_eq!(odd.display(), "\u{FFFD}\u{FFFD}aé");
        assert_eq!(odd.to_hex(), "ff0a61c3a9");
        assert_eq!(Ssid::from_hex("ff0a61c3a9"), Some(odd));
        assert_eq!(Ssid::from_hex("ff0"), None);
        assert_eq!(Ssid::from_hex("zz"), None);
        assert_eq!(Ssid::from_hex(""), None);
        assert_eq!(Ssid::from_hex("é1"), None);
    }

    #[test]
    fn passwords() {
        assert_eq!(Psk::parse("1234567"), Err(PskError::TooShort));
        assert_eq!(Psk::parse(""), Err(PskError::TooShort));
        assert!(Psk::parse("12345678").is_ok());
        assert!(Psk::parse(&"a".repeat(63)).is_ok());
        assert_eq!(Psk::parse(&"g".repeat(64)), Err(PskError::TooLong));
        assert!(Psk::parse(&"ab".repeat(32)).is_ok());
        assert_eq!(Psk::parse("mot de passé"), Err(PskError::InvalidCharacters));
        assert_eq!(Psk::parse("12345678\n"), Err(PskError::InvalidCharacters));
        assert_eq!(format!("{:?}", Psk::parse("secret123")), "Ok(Psk(…))");
    }

    #[test]
    fn visible_networks() {
        let own = ssid("Nabaztag-664");
        let scan = vec![
            network("Freebox", 40, true),
            network("Nabaztag-664", 99, false),
            network("Voisin", 70, true),
            network("Freebox", 60, true),
            VisibleNetwork {
                ssid: Ssid(vec![0, 0, 0]),
                strength: 90,
                secured: true,
            },
        ];
        assert_eq!(
            visible(scan, &own),
            [network("Voisin", 70, true), network("Freebox", 60, true)]
        );
    }

    #[test]
    fn candidate_connections() {
        let list = [
            known("Ancien", 10, false),
            known("Freebox", 30, false),
            known("Cache", 20, true),
        ];
        let seen = [network("Freebox", 50, true), network("Ancien", 50, true)];
        let names = |c: Vec<Known>| c.into_iter().map(|k| k.id).collect::<Vec<_>>();
        assert_eq!(
            names(candidates(&list, Some(&seen))),
            ["Freebox", "Cache", "Ancien"]
        );
        assert_eq!(names(candidates(&list, Some(&[]))), ["Cache"]);
        assert_eq!(
            names(candidates(&list, None)),
            ["Freebox", "Cache", "Ancien"]
        );
    }

    #[test]
    fn failures() {
        assert_eq!(Failure::from_reason(7), Failure::WrongPassword);
        assert_eq!(Failure::from_reason(8), Failure::WrongPassword);
        assert_eq!(Failure::from_reason(53), Failure::NotFound);
        assert_eq!(Failure::from_reason(5), Failure::NoAddress);
        assert_eq!(Failure::from_reason(11), Failure::Timeout);
        assert_eq!(Failure::from_reason(36), Failure::Other(36));
    }

    #[test]
    fn an_activation_from_the_access_point() {
        use device_state::*;
        let mut attempt = Attempt::default();
        // The access point goes down first: not a failure.
        assert_eq!(attempt.on_state(DEACTIVATING, 60), None);
        assert_eq!(attempt.on_state(DISCONNECTED, 60), None);
        assert_eq!(attempt.on_state(PREPARE, 0), None);
        assert_eq!(attempt.on_state(70, 0), None);
        assert_eq!(attempt.on_state(ACTIVATED, 0), Some(Outcome::Activated));
    }

    #[test]
    fn a_wrong_password() {
        use device_state::*;
        let mut attempt = Attempt::default();
        assert_eq!(attempt.on_state(PREPARE, 0), None);
        assert_eq!(attempt.on_state(60, 0), None);
        assert_eq!(
            attempt.on_state(FAILED, 7),
            Some(Outcome::Failed(Failure::WrongPassword))
        );
        // A disconnection after the start is a failure too.
        let mut attempt = Attempt::default();
        attempt.on_state(PREPARE, 0);
        assert_eq!(
            attempt.on_state(DISCONNECTED, 53),
            Some(Outcome::Failed(Failure::NotFound))
        );
    }

    #[test]
    fn an_activated_device_before_the_start_is_another_connection() {
        let mut attempt = Attempt::default();
        assert_eq!(attempt.on_state(device_state::ACTIVATED, 0), None);
    }

    #[test]
    fn a_failure_before_the_start_is_the_previous_connection() {
        use device_state::*;
        let mut attempt = Attempt::default();
        assert_eq!(attempt.on_state(FAILED, 7), None);
        assert_eq!(attempt.on_state(DISCONNECTED, 7), None);
        assert_eq!(attempt.on_state(PREPARE, 0), None);
        assert_eq!(attempt.on_state(ACTIVATED, 0), Some(Outcome::Activated));
    }
}
