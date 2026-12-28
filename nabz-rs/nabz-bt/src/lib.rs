//! nabz-bt: is a phone at home? The small privileged daemon of
//! Welcome home, the only program of nabz that touches the Bluetooth chip. It
//! asks a phone for its name (HCI Remote Name Request on its classic
//! address: no pairing, no bluetoothd) and only keeps whether it answered.
//! Its protocol, and what nabz and nabweb-rs share with it, are in the
//! crate `nabpresence`.
//!
//! With the Bluetooth speaker on (1.15, docs/enceinte-bluetooth.md),
//! bluetoothd runs too: nabz-bt then leaves the scan of the chip to it
//! before each question (the paired phones must still reach the rabbit),
//! and hides the rabbit when nabz asks (`hide`: connectable only, read
//! back), after each pairing window.
//!
//! - [`hci`]: the HCI commands it sends and the events it reads;
//! - [`probe`]: one question to the chip, from the settings of the controller
//!   to the answer of the phone (a short call, for the Wi-Fi), and `hide`;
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

    /// The speaker (1.15): its bluetoothd makes the directory that tells
    /// nabz-bt to keep the rabbit connectable; BlueALSA follows it; the
    /// script, its configuration and its D-Bus policy are those delivered.
    #[test]
    fn speaker_units_agree() {
        use nabpresence::protocol::SPEAKER_ON;
        let bluetoothd = include_str!("../nabz-enceinte-bluetoothd.service");
        let directory = SPEAKER_ON.strip_prefix("/run/").unwrap_or_default();
        for line in [
            format!("RuntimeDirectory={directory}"),
            "Type=dbus".to_owned(),
            "BusName=org.bluez".to_owned(),
            "Wants=nabz-enceinte-bluealsa.service".to_owned(),
            "ExecStartPre=+/opt/nabz/share/nabz-bt/enceinte.sh preparer".to_owned(),
            "WantedBy=multi-user.target".to_owned(),
        ] {
            assert!(bluetoothd.lines().any(|l| l == line), "{line}");
        }
        let start = bluetoothd
            .lines()
            .find_map(|l| l.strip_prefix("ExecStart="))
            .unwrap_or_default();
        assert!(
            start.contains(" -f /opt/nabz/share/nabz-bt/enceinte.conf "),
            "{start}"
        );
        // No keyboards nor mice: the flaw CVE-2023-45866.
        assert!(start.contains(" -P input,hog,"), "{start}");
        let bluealsa = include_str!("../nabz-enceinte-bluealsa.service");
        for line in [
            "BindsTo=nabz-enceinte-bluetoothd.service",
            "BusName=org.bluealsa",
            "ExecStart=/usr/bin/bluealsa -p a2dp-sink",
        ] {
            assert!(bluealsa.lines().any(|l| l == line), "{line}");
        }
        assert!(!bluealsa.lines().any(|l| l == "[Install]"));
        let turn_on = include_str!("../nabz-enceinte-allumer.service");
        assert!(
            turn_on
                .lines()
                .any(|l| l == "ExecStart=/opt/nabz/share/nabz-bt/enceinte.sh allumer")
        );
        let policy = include_str!("../nabz-enceinte-dbus.conf");
        for user in ["nabz", "nabweb", "nobody"] {
            assert!(
                policy.contains(&format!("<policy user=\"{user}\">")),
                "{user}"
            );
        }
        // nabweb: no BlueALSA.
        let nabweb = policy
            .split("<policy user=\"nabweb\">")
            .nth(1)
            .and_then(|rest| rest.split("</policy>").next())
            .unwrap_or_default();
        assert!(!nabweb.contains("org.bluealsa") && nabweb.contains("RemoveDevice"));
        // The policy of BlueZ lets every local user call it: refused first
        // to all but nabz, then given back (the last rule wins).
        for user in ["nabweb", "nobody", "www-data", "postgres"] {
            let rules = policy
                .split(&format!("<policy user=\"{user}\">"))
                .nth(1)
                .and_then(|rest| rest.split("</policy>").next())
                .unwrap_or_default();
            assert!(
                rules
                    .trim_start()
                    .starts_with("<deny send_destination=\"org.bluez\"/>"),
                "{user}: {rules}"
            );
        }
        // Their logs hold the addresses of the phones: none below critical.
        for unit in [bluetoothd, bluealsa] {
            assert!(unit.lines().any(|l| l == "LogLevelMax=crit"), "{unit}");
        }
        let conf = include_str!("../enceinte.conf");
        for line in [
            "Name = Nabaztag",
            "ReconnectAttempts = 0",
            "JustWorksRepairing = never",
        ] {
            assert!(conf.lines().any(|l| l == line), "{line}");
        }
    }
}
