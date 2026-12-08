//! The SSH server of the rabbit, as the card of the System page
//! (`pages/ssh.rs`) shows it and the tool `nabweb-appli` switches it
//! (`appli_tool`, `ssh on|off`): the units of [`SSH_UNITS`] that systemd
//! loads, nothing assumed. On the rabbit, Dropbear is a SysV script
//! (`/etc/init.d/dropbear`), loaded by systemd as a generated unit
//! (`UnitFileState=generated`, enabled through `systemd-sysv-install`).

/// The SSH servers looked for, in this order: Dropbear (DietPi, the
/// rabbit), then OpenSSH, its socket (activation per connection) before
/// its service: disabled first, it does not start the service again.
pub const SSH_UNITS: [&str; 3] = ["dropbear.service", "ssh.socket", "ssh.service"];

/// The port of the SSH servers of the rabbit.
pub const SSH_PORT: u16 = 22;

/// The TCP connections of the system, IPv4 and IPv6.
const TCP_TABLES: [&str; 2] = ["/proc/net/tcp", "/proc/net/tcp6"];

/// Whether systemd loads `unit` (from `systemctl show --property=LoadState
/// --value`): the units acted upon. A masked unit, or one systemd does not
/// know, is left alone.
pub fn is_loaded(load_state: &str) -> bool {
    load_state.trim() == "loaded"
}

/// The connections established on local port `port`, from a table of
/// `/proc/net/tcp` (state 01, ESTABLISHED).
pub fn connections(table: &str, port: u16) -> usize {
    let local_port = format!(":{port:04X}");
    table
        .lines()
        .skip(1)
        .filter(|line| {
            let mut fields = line.split_whitespace();
            let local = fields.nth(1).unwrap_or_default();
            let state = fields.nth(1).unwrap_or_default();
            local.ends_with(&local_port) && state == "01"
        })
        .count()
}

/// The SSH connections open now.
pub fn open_connections() -> usize {
    TCP_TABLES
        .iter()
        .map(|table| {
            connections(
                &std::fs::read_to_string(table).unwrap_or_default(),
                SSH_PORT,
            )
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A /proc/net/tcp: a server listening on 22, a connection on 22, a
    /// connection from the rabbit to another server's 22, the web
    /// interface.
    const TCP: &str = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode
   0: 00000000:0016 00000000:0000 0A 00000000:00000000 00:00000000 00000000     0        0 1 1
   1: 0201A8C0:0016 1401A8C0:D431 01 00000000:00000000 02:00093C3A 00000000     0        0 2 4
   2: 0201A8C0:9C40 1501A8C0:0016 01 00000000:00000000 00:00000000 00000000  1000        0 3 1
   3: 0100007F:0050 0100007F:A3B2 01 00000000:00000000 00:00000000 00000000    33        0 4 1
";

    #[test]
    fn connexions_ouvertes() {
        assert_eq!(connections(TCP, 22), 1);
        assert_eq!(connections(TCP, 80), 1);
        assert_eq!(connections(TCP, 2222), 0);
        assert_eq!(connections("", 22), 0);
        let tcp6 = "  sl  local_address remote_address st\n   0: 00000000000000000000000001000000:0016 00000000000000000000000001000000:B2C4 01 0\n";
        assert_eq!(connections(tcp6, 22), 1);
    }

    #[test]
    fn unites_chargees() {
        assert!(is_loaded("loaded\n"));
        for state in ["not-found", "masked", "error", ""] {
            assert!(!is_loaded(state), "{state}");
        }
    }
}
