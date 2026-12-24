//! Which addresses can be reached on the Internet, shared by nabweb-rs
//! (the publications of the third-party applications) and nabz (the
//! podcasts): the addresses given by a third party must not lead to the
//! rabbit or to the local network (no request forgery).

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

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
