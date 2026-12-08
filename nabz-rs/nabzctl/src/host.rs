//! A rabbit reached from another computer (`--host`), through SSH: nabd
//! listens on 127.0.0.1 only (its protocol has no authentication, and no
//! port is opened here). `ssh -W 127.0.0.1:10543` hands the connection of
//! the SSH server to nabd over the standard input and output of ssh: no
//! program on the rabbit, no local port, and the user's SSH keys and
//! configuration. The name is checked, then given to ssh as an argument
//! after `--` (no shell): it can be neither an option nor a command.

use std::fmt;

use anyhow::{Result, bail};
use tokio::process::Command;

/// The longest name accepted (a user, `@`, a host name of 253 bytes).
const MAX_LENGTH: usize = 300;

/// The SSH destination of a rabbit: `[user@]host`, the host a name, an
/// alias of the SSH configuration or an IP address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Host(String);

impl Host {
    /// Refuses anything else than letters, digits and `.-_:` (IPv6), one
    /// `@` after a user name, and a name that starts like an option.
    pub fn parse(text: &str) -> Result<Host> {
        if text.is_empty() || text.len() > MAX_LENGTH {
            bail!("invalid host: empty or longer than {MAX_LENGTH} bytes");
        }
        let (user, host) = match text.split_once('@') {
            Some((user, host)) => (Some(user), host),
            None => (None, text),
        };
        let valid = |part: &str, extra: &[u8]| {
            part.bytes()
                .next()
                .is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_')
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b) || extra.contains(&b))
        };
        if user.is_some_and(|user| !valid(user, b"")) || !valid(host, b":") {
            bail!("invalid host: {text:?} ([user@]name: letters, digits, . - _ :)");
        }
        Ok(Host(text.to_owned()))
    }

    /// `ssh -W <nabd> -- <host>`: the connection to nabd on the rabbit,
    /// over the standard input and output of ssh.
    pub fn ssh(&self) -> Command {
        let mut command = Command::new("ssh");
        command.args(self.ssh_arguments());
        command
    }

    fn ssh_arguments(&self) -> [&str; 4] {
        ["-W", nabclient::ADDRESS, "--", &self.0]
    }
}

impl fmt::Display for Host {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noms_acceptes() -> Result<()> {
        for name in [
            "lapin",
            "lapin.local",
            "dietpi@lapin.local",
            "root@203.0.113.7",
            "fe80::1",
            "nab_2",
        ] {
            assert_eq!(Host::parse(name)?.to_string(), name);
        }
        Ok(())
    }

    #[test]
    fn noms_hostiles_refuses() {
        for name in [
            "",
            "-oProxyCommand=touch /tmp/pirate",
            "lapin -oProxyCommand=x",
            "lapin;reboot",
            "lapin$(reboot)",
            "lapin`id`",
            "lapin\nreboot",
            "lapin\u{0}",
            "@lapin",
            "-l@lapin",
            "dietpi@-oProxyCommand=x",
            "a@b@c",
            "lapin/../x",
            ".lapin",
            "lapin ",
            "lapïn",
        ] {
            assert!(Host::parse(name).is_err(), "{name:?} accepted");
        }
        assert!(Host::parse(&"a".repeat(MAX_LENGTH + 1)).is_err());
    }

    /// The name is the last argument, after `--`.
    #[test]
    fn arguments_de_ssh() -> Result<()> {
        let host = Host::parse("dietpi@lapin.local")?;
        assert_eq!(
            host.ssh_arguments(),
            ["-W", "127.0.0.1:10543", "--", "dietpi@lapin.local"]
        );
        Ok(())
    }
}
