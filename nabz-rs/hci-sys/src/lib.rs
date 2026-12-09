//! The raw HCI socket of Linux (Bluetooth), for nabz-bt: the only system
//! calls of nabz-bt that the standard library and rustix do not offer in
//! safe Rust, behind a safe interface.
//!
//! - `socket(AF_BLUETOOTH, SOCK_RAW, BTPROTO_HCI)`, bound to one controller
//!   on its raw channel (`HCI_CHANNEL_RAW`), with an event filter
//!   (`setsockopt(SOL_HCI, HCI_FILTER)`);
//! - `ioctl(HCIDEVUP)`, which powers a controller on (`nabz-bt up`, run as
//!   root by systemd before the daemon, which then keeps `CAP_NET_RAW` only).
//!
//! Reading, writing and waiting on the socket are safe (rustix, in
//! nabz-bt). Linux only; the kernel checks the rights: `CAP_NET_RAW` for the
//! raw socket and the commands it sends, `CAP_NET_ADMIN` for `HCIDEVUP`.
//! Each `unsafe` block has its `SAFETY:` comment.

#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::io;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd};

/// `BTPROTO_HCI` (include/net/bluetooth/bluetooth.h).
const BTPROTO_HCI: libc::c_int = 1;
/// `SOL_HCI` (include/net/bluetooth/hci.h).
const SOL_HCI: libc::c_int = 0;
/// `HCI_FILTER`, the option of `SOL_HCI`.
const HCI_FILTER: libc::c_int = 2;
/// `HCI_CHANNEL_RAW`: the commands and events of the controller, shared with
/// the kernel.
const HCI_CHANNEL_RAW: u16 = 0;
/// `HCIDEVUP`, `_IOW('H', 201, int)`: the same number on ARM and x86-64.
const HCIDEVUP: u32 = 0x4004_48c9;

/// `struct sockaddr_hci`.
#[repr(C)]
struct SockaddrHci {
    family: libc::sa_family_t,
    device: u16,
    channel: u16,
}

/// `struct hci_ufilter`: the packets the socket receives. Its two bytes of
/// padding are a field, set to zero: the kernel gets no uninitialized byte.
#[repr(C)]
struct HciUfilter {
    type_mask: u32,
    event_mask: [u32; 2],
    opcode: u16,
    _padding: u16,
}

// The layouts of the kernel (include/net/bluetooth/hci_sock.h), checked at
// compile time on every target.
const _: () = {
    assert!(size_of::<SockaddrHci>() == 6);
    assert!(std::mem::offset_of!(SockaddrHci, device) == 2);
    assert!(std::mem::offset_of!(SockaddrHci, channel) == 4);
    assert!(size_of::<HciUfilter>() == 16);
    assert!(std::mem::offset_of!(HciUfilter, event_mask) == 4);
    assert!(std::mem::offset_of!(HciUfilter, opcode) == 12);
};

/// What the socket receives: packet types (bit `n` for type `n`, 4 for the
/// events) and event codes (bit `n` of the 64 for event `n`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Filter {
    pub packet_types: u32,
    pub events: u64,
}

impl Filter {
    /// Only these events (packet type 4, `HCI_EVENT_PKT`); codes above 63
    /// are left out (none is needed).
    pub fn events(codes: &[u8]) -> Filter {
        Filter {
            packet_types: 1 << 4,
            events: codes
                .iter()
                .filter(|code| **code < 64)
                .fold(0, |mask, code| mask | 1 << code),
        }
    }
}

/// A raw HCI socket bound to controller `device` (0: hci0), non-blocking,
/// closed on exec, receiving only what `filter` lets through.
///
/// # Errors
/// The errors of the kernel: no Bluetooth in the kernel (`EAFNOSUPPORT`),
/// no such controller (`ENODEV`), no right (`EPERM`).
pub fn open_raw(device: u16, filter: Filter) -> io::Result<OwnedFd> {
    // SAFETY: socket() takes integers only and returns a new descriptor or -1.
    let fd = unsafe {
        libc::socket(
            libc::AF_BLUETOOTH,
            libc::SOCK_RAW | libc::SOCK_CLOEXEC | libc::SOCK_NONBLOCK,
            BTPROTO_HCI,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: fd is a descriptor just returned by socket(), owned by no one
    // else: the OwnedFd closes it, once.
    let socket = unsafe { OwnedFd::from_raw_fd(fd) };
    let address = SockaddrHci {
        family: libc::AF_BLUETOOTH as libc::sa_family_t,
        device,
        channel: HCI_CHANNEL_RAW,
    };
    // SAFETY: the pointer and the length describe `address`, a live
    // `sockaddr_hci` (repr(C)), which the kernel only reads.
    let bound = unsafe {
        libc::bind(
            socket.as_raw_fd(),
            std::ptr::from_ref(&address).cast::<libc::sockaddr>(),
            size_of::<SockaddrHci>() as libc::socklen_t,
        )
    };
    if bound < 0 {
        return Err(io::Error::last_os_error());
    }
    let ufilter = HciUfilter {
        type_mask: filter.packet_types,
        // Low word first, as the kernel reads the mask.
        event_mask: [filter.events as u32, (filter.events >> 32) as u32],
        // 0: the events of every command.
        opcode: 0,
        _padding: 0,
    };
    // SAFETY: the pointer and the length describe `ufilter`, a live
    // `hci_ufilter` (repr(C)), which the kernel only reads.
    let set = unsafe {
        libc::setsockopt(
            socket.as_raw_fd(),
            SOL_HCI,
            HCI_FILTER,
            std::ptr::from_ref(&ufilter).cast::<libc::c_void>(),
            size_of::<HciUfilter>() as libc::socklen_t,
        )
    };
    if set < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(socket)
}

/// Powers controller `device` on (`HCIDEVUP`), through a raw HCI socket of
/// its own; already on is not an error. Needs `CAP_NET_ADMIN`.
///
/// # Errors
/// The errors of the kernel: no Bluetooth (`EAFNOSUPPORT`), no such
/// controller (`ENODEV`), no right (`EPERM`), the controller does not start
/// (`EIO`, `ETIMEDOUT`…).
pub fn power_on(device: u16) -> io::Result<()> {
    let socket = open_raw(device, Filter::default())?;
    device_up(socket.as_fd(), device)
}

fn device_up(fd: BorrowedFd<'_>, device: u16) -> io::Result<()> {
    // SAFETY: HCIDEVUP takes the number of the controller as an integer
    // argument, not a pointer; fd is a live descriptor (borrowed).
    let result = unsafe {
        libc::ioctl(
            fd.as_raw_fd(),
            HCIDEVUP as libc::Ioctl,
            libc::c_ulong::from(device),
        )
    };
    if result < 0 {
        let error = io::Error::last_os_error();
        if error.raw_os_error() == Some(libc::EALREADY) {
            return Ok(());
        }
        return Err(error);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_filters() {
        let filter = Filter::events(&[0x07, 0x0e, 0x0f, 200]);
        assert_eq!(filter.packet_types, 0x10);
        assert_eq!(filter.events, (1 << 7) | (1 << 14) | (1 << 15));
        assert_eq!(Filter::events(&[63]).events, 1 << 63);
    }

    #[test]
    fn hcidevup_number() {
        // _IOW('H', 201, int): direction write (1 << 30), size 4, type 'H', number 201.
        let expected = (1u32 << 30) | (4 << 16) | (u32::from(b'H') << 8) | 201;
        assert_eq!(HCIDEVUP, expected);
    }
}
