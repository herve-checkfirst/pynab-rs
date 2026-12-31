//! Which addresses can be reached on the Internet, shared by nabweb-rs
//! (the publications of the third-party applications, the radios typed or
//! from elsewhere: [`allowed`]) and nabz (the podcasts, the webhooks): the
//! addresses given by a third party must not lead to the rabbit or to the
//! local network (no request forgery); nor those sent by another rabbit of
//! the warren ([`leads_home`], [`is_local_host`]). And those of the rabbit
//! itself ([`is_the_rabbit`]), which an address given by its owner (a
//! webhook, a radio, often on the local network) must not lead to either.
//! And whether an address chosen by the owner may reach the local network
//! at all ([`is_house_host`]): the radios typed (nabweb-rs) and every sound
//! read at an address by nabd-rs, at each name resolved and each
//! redirection.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};

/// The IPv4 address an IPv6 one carries, as the network delivers it:
/// mapped (`::ffff:a.b.c.d`), translated (`::ffff:0:a.b.c.d`), NAT64
/// (`64:ff9b::/96`), 6to4 (`2002::/16`).
pub fn embedded_ipv4(v6: Ipv6Addr) -> Option<Ipv4Addr> {
    if let Some(v4) = v6.to_ipv4_mapped() {
        return Some(v4);
    }
    let segments = v6.segments();
    let octets = v6.octets();
    let [.., a, b, c, d] = octets;
    if segments[..6] == [0, 0, 0, 0, 0xffff, 0] || segments[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
        return Some(Ipv4Addr::new(a, b, c, d));
    }
    if segments[0] == 0x2002 {
        let [_, _, a, b, c, d, ..] = octets;
        return Some(Ipv4Addr::new(a, b, c, d));
    }
    None
}

/// Whether an address can be reached on the Internet: not the rabbit, not
/// the local network, not a reserved, documentation or tunnel range.
/// Mapped and translated IPv4 addresses are judged as IPv4.
pub fn is_public(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(v4) => is_public_v4(v4),
        IpAddr::V6(v6) => {
            if let Some(v4) = embedded_ipv4(v6) {
                return is_public_v4(v4);
            }
            let segments = v6.segments();
            !(v6.is_unspecified()
                || v6.is_loopback()
                || v6.is_multicast()
                // ::/96 (IPv4-compatible, deprecated), unique local
                // fc00::/7, link-local fe80::/10, site-local fec0::/10,
                // documentation 2001:db8::/32, discard 100::/64, Teredo
                // 2001::/32 (an IPv4 address behind it), ORCHID
                // 2001:10::/28, local-use NAT64 64:ff9b:1::/48.
                || segments[..6] == [0; 6]
                || segments[0] & 0xfe00 == 0xfc00
                || segments[0] & 0xffc0 == 0xfe80
                || segments[0] & 0xffc0 == 0xfec0
                || segments[..2] == [0x2001, 0xdb8]
                || segments[..4] == [0x100, 0, 0, 0]
                || segments[..2] == [0x2001, 0]
                || (segments[0] == 0x2001 && segments[1] & 0xfff0 == 0x10)
                || segments[..3] == [0x64, 0xff9b, 1])
        }
    }
}

/// Whether an address is the rabbit itself, or its link only: the loopback,
/// the unspecified address (the rabbit for most systems), a link-local one
/// (169.254/16, fe80::/10), or an address of one of its interfaces (its
/// address on the local network, or a public one in IPv6: [`is_own`]).
/// Mapped and translated IPv4 addresses are judged as IPv4. The one rule
/// of nabz (the webhooks) and of nabweb-rs (the radios, the publications).
pub fn is_the_rabbit(address: IpAddr) -> bool {
    is_rabbit_or_link(address) || is_own(address)
}

/// Whether the host of a URL (as `Url::host_str` gives it, an IPv6
/// address between brackets) is the rabbit itself: none, `localhost`
/// ([`is_localhost`]), or an address [`is_the_rabbit`]. A name goes through
/// the resolver instead.
pub fn is_rabbit_host(host: &str) -> bool {
    host.is_empty() || is_localhost(host) || literal(host).is_some_and(is_the_rabbit)
}

/// Whether the host of a URL (as [`is_rabbit_host`] takes it) is the
/// rabbit itself, or an address written as such that is not public (the
/// local network…): what an address given by a third party (a podcast, a
/// rabbit of the warren) must never be. A name is judged when it is
/// resolved.
pub fn is_local_host(host: &str) -> bool {
    host.is_empty() || is_localhost(host) || literal(host).is_some_and(|ip| !allowed(ip, false))
}

/// Whether a name is `localhost`, which the systems resolve to the
/// loopback (RFC 6761): in any case, with a final dot, and every name under
/// it (`a.localhost`).
fn is_localhost(host: &str) -> bool {
    let name = host.trim_end_matches('.').to_ascii_lowercase();
    name == "localhost" || name.ends_with(".localhost")
}

/// The IP address a host is, if it is written as one (an IPv6 address
/// between brackets); None: a name.
fn literal(host: &str) -> Option<IpAddr> {
    host.trim_start_matches('[')
        .trim_end_matches(']')
        .parse()
        .ok()
}

/// Whether a request may go to `address`: a public one, or, if the local
/// network is allowed, any; never the rabbit itself (its loopback, its
/// link-local addresses, its address on the local network or a public one
/// in IPv6: [`is_the_rabbit`]). The one rule of the downloads of nabweb-rs
/// (`allow_private`: the setting `private_addresses`, or a radio typed by
/// its owner) and, without the local network, of what another rabbit sends
/// ([`is_local_host`]).
pub fn allowed(address: IpAddr, allow_private: bool) -> bool {
    (is_public(address) || allow_private) && !is_the_rabbit(address)
}

/// Suffixes that only a local network resolves: `.local` (mDNS), the names
/// boxes give their devices (`.lan`, `.home`, `.localdomain`), RFC 8375
/// (`.home.arpa`), ICANN's private use (`.internal`). Public DNS never
/// answers them, so a site of the Internet cannot borrow them: the names
/// of the rabbit (nabweb-rs, the check of `Host`) and of the house
/// ([`is_house_host`]).
pub const LOCAL_SUFFIXES: [&str; 6] = [
    "local",
    "lan",
    "home",
    "home.arpa",
    "internal",
    "localdomain",
];

/// Whether the host of a URL (as [`is_rabbit_host`] takes it) says the
/// local network. It does if it is an address written as such that is not
/// public. It does if it is a name of the house: a name without a dot
/// (`nas`), or under a suffix no public DNS serves (`nas.local`,
/// `radio.home.arpa`: [`LOCAL_SUFFIXES`]). Any other name is a name of the
/// Internet: anyone can buy it and point it anywhere, again and again, so it
/// must lead to the Internet only.
///
/// The one rule of a sound chosen by the owner (1.19): a radio typed in the
/// card (nabweb-rs), a sound read at an address by nabd-rs. Its names and
/// redirections are then judged by [`allowed`], with the local network
/// allowed only if the first host is of the house. So a name of the
/// Internet resolved again later cannot lead to the house (DNS rebinding).
///
/// Also where the cards of nabweb-rs let plain http go without a word: the
/// message server, the MQTT broker and the webhook of the automations.
pub fn is_house_host(host: &str) -> bool {
    if let Some(address) = literal(host) {
        return !is_public(address);
    }
    let name = host.trim_end_matches('.').to_ascii_lowercase();
    !name.contains('.')
        || LOCAL_SUFFIXES.iter().any(|suffix| {
            name.strip_suffix(suffix)
                .is_some_and(|rest| rest.ends_with('.'))
        })
}

/// Whether an address of the web, as another rabbit of the warren sends
/// it (1.16), leads to the house: not readable as a URL, or its host
/// [`is_local_host`]. Read as the fetchers of the rabbit read it (WHATWG):
/// `http://2130706433/` is 127.0.0.1. The one rule of nabz (sending,
/// receiving) and of nabweb-rs (accepting).
pub fn leads_home(address: &str) -> bool {
    url::Url::parse(address)
        .ok()
        .is_none_or(|url| is_local_host(url.host_str().unwrap_or_default()))
}

/// The loopback, the unspecified address, the link-local ranges (IPv4,
/// IPv6, and IPv4 within IPv6), the deprecated IPv4-compatible ::/96.
fn is_rabbit_or_link(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_unspecified() || v4.is_link_local(),
        IpAddr::V6(v6) => match embedded_ipv4(v6) {
            Some(v4) => is_rabbit_or_link(IpAddr::V4(v4)),
            None => {
                v6.is_loopback()
                    || v6.is_unspecified()
                    || v6.segments()[0] & 0xffc0 == 0xfe80
                    || v6.segments()[..6] == [0; 6]
            }
        },
    }
}

/// Whether `address` (or the IPv4 address it carries) is one of the
/// rabbit's own: the system lets a socket be bound to it (an address of
/// another machine cannot be: `EADDRNOTAVAIL`). Asked of the system at each
/// check, without reading its interfaces: they change (DHCP, Wi-Fi).
fn is_own(address: IpAddr) -> bool {
    let bindable = |address: IpAddr| UdpSocket::bind(SocketAddr::new(address, 0)).is_ok();
    let carried = match address {
        IpAddr::V6(v6) => embedded_ipv4(v6).map(IpAddr::V4),
        IpAddr::V4(_) => None,
    };
    bindable(address) || carried.is_some_and(bindable)
}

fn is_public_v4(v4: Ipv4Addr) -> bool {
    let [a, b, c, _] = v4.octets();
    !(v4.is_unspecified()
        || v4.is_loopback()
        || v4.is_private()
        || v4.is_link_local()
        || v4.is_broadcast()
        || v4.is_multicast()
        || v4.is_documentation()
        || a == 0
        // Shared address space (carrier-grade NAT) 100.64.0.0/10,
        // IETF protocol assignments 192.0.0.0/24, benchmarking
        // 198.18.0.0/15, reserved 240.0.0.0/4.
        || (a == 100 && b & 0xc0 == 64)
        || (a == 192 && b == 0 && c == 0)
        || (a == 198 && b & 0xfe == 18)
        || a >= 240)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rabbit_itself() {
        let v4 = |a, b, c, d| IpAddr::V4(Ipv4Addr::new(a, b, c, d));
        let v6 = |segments: [u16; 8]| IpAddr::V6(Ipv6Addr::from(segments));
        for rabbit in [
            v4(127, 0, 0, 1),
            v4(127, 1, 2, 3),
            v4(0, 0, 0, 0),
            v6([0, 0, 0, 0, 0, 0, 0, 1]),
            v6([0; 8]),
            v6([0, 0, 0, 0, 0, 0xffff, 0x7f00, 1]),
            // Its link only.
            v4(169, 254, 1, 1),
            v6([0xfe80, 0, 0, 0, 0, 0, 0, 1]),
            v6([0, 0, 0, 0, 0, 0xffff, 0xa9fe, 0x0101]),
        ] {
            assert!(is_the_rabbit(rabbit), "{rabbit}");
        }
        // The local network is allowed (n8n, Home Assistant at home).
        for other in [
            v4(192, 0, 2, 10),
            v4(10, 0, 0, 2),
            v6([0xfd00, 0, 0, 0, 0, 0, 0, 1]),
            v6([0x2001, 0xdb8, 0, 0, 0, 0, 0, 1]),
        ] {
            assert!(!is_the_rabbit(other), "{other}");
        }
    }

    /// An address of the machine itself is found by binding a socket to it
    /// (127.0.0.1 is one on any machine); a documentation address is not.
    #[test]
    fn bindable_addresses_are_the_rabbit() {
        assert!(is_own(IpAddr::V4(Ipv4Addr::LOCALHOST)));
        assert!(is_own(IpAddr::V6(Ipv4Addr::LOCALHOST.to_ipv6_mapped())));
        assert!(!is_own(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 10))));
    }

    /// What an address sent by another rabbit must never reach: the rabbit,
    /// the local network written as such (IPv4 hidden in IPv6 too).
    #[test]
    fn local_hosts() {
        for host in [
            "",
            "localhost",
            "127.0.0.1",
            "[::1]",
            "10.0.2.1",
            "169.254.1.1",
            "[fe80::1]",
            "[fd12:3456::1]",
            "[::ffff:c0a8:101]",
            "192.0.2.10",
            "localhost.",
            "a.localhost",
        ] {
            assert!(is_local_host(host), "{host}");
        }
        for host in ["radio.example.org", "100.128.0.1", "[2a01:cb00::1]"] {
            assert!(!is_local_host(host), "{host}");
        }
    }

    /// The addresses of the warren, read as the fetchers read them: a
    /// number, a hexadecimal part or a user before the host change nothing.
    #[test]
    fn addresses_leading_home() {
        for address in [
            "http://10.0.2.10/flux",
            "http://2130706433/",
            "http://0x7f.1/",
            "http://0300.0250.0001.0012/",
            "https://user:secret@127.0.0.1/",
            "http://[::ffff:c0a8:10a]/",
            "http://LOCALHOST:8080/",
            "http://localhost./",
            "http://a.localhost/",
            "http://radio.LocalHost.:8000/",
            "file:///etc/passwd",
            "pas une adresse",
            "",
        ] {
            assert!(leads_home(address), "{address}");
        }
        for address in [
            "https://radio.example.org/fip.mp3",
            "http://100.128.0.1:8000/flux",
            "https://[2a01:cb00::1]/rss",
        ] {
            assert!(!leads_home(address), "{address}");
        }
    }

    /// The hosts that say the house (the local network written as such,
    /// IPv4 hidden in IPv6 too, the names no public DNS serves), and the
    /// names of the Internet, whatever they point to.
    #[test]
    fn hosts_of_the_house() {
        for host in [
            "10.0.2.15",
            "[::ffff:a00:20f]",
            "[fd12:3456::1]",
            "192.0.2.10",
            "nas",
            "nas.",
            "NAS.Local",
            "radio.local.",
            "radio.home.arpa",
            "icecast.lan",
            "radio.home",
            "radio.internal",
            "radio.localdomain",
        ] {
            assert!(is_house_host(host), "{host}");
        }
        for host in [
            "radio.example.org",
            "radio.example.org.",
            "local.example.org",
            "radio.mylan",
            "home.arpa.example.org",
            "100.128.0.1",
            "[2a01:cb00::1]",
            "[::ffff:101:101]",
        ] {
            assert!(!is_house_host(host), "{host}");
        }
    }

    #[test]
    fn hosts_of_the_rabbit() {
        for host in [
            "",
            "localhost",
            "LOCALHOST",
            "127.0.0.1",
            "[::1]",
            "[::ffff:127.0.0.1]",
            "0.0.0.0",
            "169.254.1.1",
            "[fe80::1]",
            "LOCALHOST.",
            "a.localhost",
        ] {
            assert!(is_rabbit_host(host), "{host}");
        }
        for host in [
            "192.0.2.10",
            "[2001:db8::1]",
            "n8n.example.org",
            "localhost.example.org",
            "notlocalhost",
        ] {
            assert!(!is_rabbit_host(host), "{host}");
        }
    }

    #[test]
    fn adresses_publiques() {
        let v4 = |a, b, c, d| IpAddr::V4(Ipv4Addr::new(a, b, c, d));
        // Built from their bytes: the public export refuses private
        // addresses written in full.
        for private in [
            v4(127, 0, 0, 1),
            v4(127, 8, 9, 10),
            v4(10, 1, 2, 3),
            v4(172, 16, 0, 1),
            v4(172, 31, 255, 254),
            v4(192, 168, 1, 20),
            v4(169, 254, 169, 254),
            v4(0, 0, 0, 0),
            v4(0, 1, 2, 3),
            v4(100, 64, 0, 1),
            v4(100, 127, 255, 1),
            v4(192, 0, 0, 8),
            v4(192, 0, 2, 1),
            v4(198, 18, 0, 1),
            v4(198, 51, 100, 7),
            v4(203, 0, 113, 9),
            v4(224, 0, 0, 251),
            v4(240, 0, 0, 1),
            v4(255, 255, 255, 255),
        ] {
            assert!(!is_public(private), "{private}");
        }
        for public in [
            v4(1, 1, 1, 1),
            v4(9, 9, 9, 9),
            v4(100, 128, 0, 1),
            v4(172, 32, 0, 1),
            v4(193, 51, 24, 1),
        ] {
            assert!(is_public(public), "{public}");
        }
        let v6 = |segments: [u16; 8]| IpAddr::V6(Ipv6Addr::from(segments));
        for private in [
            v6([0, 0, 0, 0, 0, 0, 0, 1]),
            v6([0; 8]),
            v6([0xfd12, 0x3456, 0, 0, 0, 0, 0, 1]),
            v6([0xfc00, 0, 0, 0, 0, 0, 0, 1]),
            v6([0xfe80, 0, 0, 0, 0, 0, 0, 1]),
            v6([0xfec0, 0, 0, 0, 0, 0, 0, 1]),
            v6([0xff02, 0, 0, 0, 0, 0, 0, 1]),
            v6([0x2001, 0xdb8, 0, 0, 0, 0, 0, 1]),
            v6([0x100, 0, 0, 0, 0, 0, 0, 1]),
            // An address of the local network mapped in IPv6, the loopback
            // in the deprecated IPv4-compatible form, a private address
            // behind NAT64, and the 6to4 prefix of a local address.
            v6([0, 0, 0, 0, 0, 0xffff, 0xc0a8, 0x0114]),
            v6([0, 0, 0, 0, 0, 0, 0x7f00, 1]),
            v6([0x64, 0xff9b, 0, 0, 0, 0, 0x0a00, 1]),
            v6([0x2002, 0xc0a8, 0x0114, 0, 0, 0, 0, 1]),
            // Teredo, ORCHID, local-use NAT64, and a translated local
            // address (::ffff:0:a.b.c.d).
            v6([0x2001, 0, 0x4136, 0xe378, 0x8000, 0x63bf, 0x3fff, 0xfdd2]),
            v6([0x2001, 0x10, 0, 0, 0, 0, 0, 1]),
            v6([0x2001, 0x1f, 0, 0, 0, 0, 0, 1]),
            v6([0x64, 0xff9b, 1, 0, 0, 0, 0x0101, 0x0101]),
            v6([0, 0, 0, 0, 0xffff, 0, 0xc0a8, 0x0114]),
        ] {
            assert!(!is_public(private), "{private}");
        }
        for public in [
            v6([0x2a01, 0xcb00, 0, 0, 0, 0, 0, 1]),
            v6([0, 0, 0, 0, 0, 0xffff, 0x0101, 0x0101]),
            v6([0x64, 0xff9b, 0, 0, 0, 0, 0x0101, 0x0101]),
            v6([0, 0, 0, 0, 0xffff, 0, 0x0101, 0x0101]),
            v6([0x2001, 0x20, 0, 0, 0, 0, 0, 1]),
            v6([0x2001, 0x4860, 0, 0, 0, 0, 0, 0x8888]),
        ] {
            assert!(is_public(public), "{public}");
        }
    }
}
