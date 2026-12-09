//! nabz-bt: is a phone at home? The small privileged daemon of the welcome
//! by phone, the only program of nabz that touches the Bluetooth chip. It
//! asks a phone for its name (HCI Remote Name Request on its classic
//! address: no pairing, no bluetoothd) and only keeps whether it answered.
//! Its protocol, and what nabz and nabweb-rs share with it, are in the
//! crate `nabpresence`.
//!
//! - [`hci`]: the HCI commands it sends and the events it reads;
//! - [`probe`]: one question to the chip, from the settings of the controller
//!   to the answer of the phone (a short call, for the Wi-Fi);
//! - [`server`]: the questions one at a time, spaced (the antenna is shared
//!   with the Wi-Fi);
//! - [`link`]: the real chip, through the raw HCI socket of `hci-sys`.
//!
//! The name the phone gives (often the full name of its owner) is never
//! kept, logged or sent: [`hci::Event`] has no room for it, and
//! [`link`] wipes the buffer it was read into. Nothing of a phone (address,
//! answer) is logged either.

pub mod hci;
pub mod link;
pub mod probe;
pub mod server;

#[cfg(test)]
mod tests {
    use nabpresence::protocol::SOCKET;

    /// The socket of the unit is the one of the protocol, open to the group
    /// nabz only; the daemon holds one capability, the start one more.
    #[test]
    fn units_agree() {
        let socket = include_str!("../nabz-bt.socket");
        assert!(socket.contains(&format!("ListenStream={SOCKET}\n")));
        assert!(socket.contains("SocketGroup=nabz\nSocketMode=0660\n"));
        assert!(socket.lines().any(|l| l == "Backlog=4"));
        let service = include_str!("../nabz-bt.service");
        for line in [
            "DynamicUser=yes",
            "AmbientCapabilities=CAP_NET_RAW",
            "CapabilityBoundingSet=CAP_NET_RAW",
            "RestrictAddressFamilies=AF_UNIX AF_BLUETOOTH",
            "NoNewPrivileges=yes",
            "ExecStartPre=-+/opt/nabz/bin/nabz-bt up",
            "ExecStart=/opt/nabz/bin/nabz-bt",
        ] {
            assert!(service.lines().any(|l| l == line), "{line}");
        }
        assert!(!service.contains("CAP_NET_ADMIN\n"));
        // Bluetooth only lives in the first network namespace, capabilities
        // only count outside a user namespace.
        assert!(
            !service
                .lines()
                .any(|l| l.starts_with("PrivateNetwork=") || l.starts_with("PrivateUsers="))
        );
    }
}
