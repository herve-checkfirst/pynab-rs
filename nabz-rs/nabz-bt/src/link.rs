//! The real chip: a raw HCI socket on the controller (`hci-sys`), receiving
//! only the three events of [`crate::probe`]. A new socket for each
//! question: nothing left over from the previous one, and a controller that
//! came back (hciuart restarted) is found again. The controller is powered
//! on before the daemon starts (`nabz-bt up`, as root): the daemon itself
//! only holds `CAP_NET_RAW`.

use std::io;
use std::os::fd::OwnedFd;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use hci_sys::Filter;
use nabpresence::protocol::Failure;
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use zeroize::Zeroize;

use crate::hci::{self, Event};
use crate::probe::{Hci, Received, failure_of};

/// The controller: hci0, the chip of the Pi Zero W (on its UART).
pub const DEVICE: u16 = 0;
/// The longest HCI event: type, code, length, 255 bytes.
const MAX_EVENT: usize = 258;
/// The last opening failed: the warning is logged once, not at every
/// question.
static UNUSABLE: AtomicBool = AtomicBool::new(false);

/// A raw HCI socket on [`DEVICE`].
#[derive(Debug)]
pub struct Link {
    socket: OwnedFd,
    /// The controller was found off (`ENETDOWN`): only `nabz-bt up` (root)
    /// can power it on again.
    powered_off: bool,
}

impl Link {
    /// Opens the socket.
    pub fn open() -> Result<Link, Failure> {
        let filter = Filter::events(&[
            hci::REMOTE_NAME_REQUEST_COMPLETE,
            hci::COMMAND_COMPLETE,
            hci::COMMAND_STATUS,
        ]);
        match hci_sys::open_raw(DEVICE, filter) {
            Ok(socket) => {
                if UNUSABLE.swap(false, Ordering::Relaxed) {
                    tracing::info!("Bluetooth controller hci0 usable again");
                }
                Ok(Link::of(socket))
            }
            Err(error) => {
                if !UNUSABLE.swap(true, Ordering::Relaxed) {
                    tracing::warn!(%error, "Bluetooth controller hci0 not usable");
                }
                Err(failure_of(&error))
            }
        }
    }

    fn of(socket: OwnedFd) -> Link {
        Link {
            socket,
            powered_off: false,
        }
    }

    /// The controller was off: the daemon should end, so that systemd powers
    /// it on again before the next question (`ExecStartPre`).
    pub fn powered_off(&self) -> bool {
        self.powered_off
    }

    fn noted(&mut self, error: io::Error) -> io::Error {
        if error.raw_os_error() == Some(rustix::io::Errno::NETDOWN.raw_os_error()) {
            self.powered_off = true;
        }
        error
    }
}

/// Decodes the packet at the start of `buffer`, then wipes the buffer: the
/// name of a phone (up to 248 bytes after the address) never leaves this
/// function, and is not left on the stack either (zeroize writes it over in
/// a way the compiler may not remove).
fn decode_and_wipe(buffer: &mut [u8; MAX_EVENT], length: usize) -> Received {
    let received = match buffer.get(..length).map(Event::decode) {
        Some(Ok(event)) => Received::Event(event),
        Some(Err(_)) | None => Received::Malformed,
    };
    buffer.zeroize();
    received
}

impl Hci for Link {
    fn send(&mut self, packet: &[u8]) -> io::Result<()> {
        match rustix::io::write(&self.socket, packet) {
            Ok(written) if written == packet.len() => Ok(()),
            Ok(_) => Err(io::Error::from(io::ErrorKind::WriteZero)),
            Err(errno) => Err(self.noted(errno.into())),
        }
    }

    fn receive(&mut self, timeout: Duration) -> io::Result<Received> {
        let deadline = Instant::now() + timeout;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(Received::Nothing);
            }
            let wait = Timespec::try_from(left).map_err(|_| io::ErrorKind::InvalidInput)?;
            let mut fds = [PollFd::new(&self.socket, PollFlags::IN)];
            match poll(&mut fds, Some(&wait)) {
                Ok(0) => return Ok(Received::Nothing),
                Ok(_) => {}
                Err(rustix::io::Errno::INTR) => continue,
                Err(errno) => return Err(self.noted(errno.into())),
            }
            let mut buffer = [0u8; MAX_EVENT];
            match rustix::io::read(&self.socket, &mut buffer) {
                // The socket ends (controller gone): never an empty packet.
                Ok(0) => return Err(io::Error::from(io::ErrorKind::UnexpectedEof)),
                Ok(length) => return Ok(decode_and_wipe(&mut buffer, length)),
                Err(rustix::io::Errno::AGAIN | rustix::io::Errno::INTR) => {}
                Err(errno) => return Err(self.noted(errno.into())),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::net::UnixDatagram;

    use super::*;
    use crate::hci::tests::name_complete;
    use crate::probe::tests::alice;

    /// A link on one end of a pair of datagram sockets (one packet per
    /// read, as the HCI socket), the test writing on the other.
    fn pair() -> io::Result<(Link, UnixDatagram)> {
        let (ours, theirs) = UnixDatagram::pair()?;
        Ok((Link::of(OwnedFd::from(ours)), theirs))
    }

    #[test]
    fn name_not_kept_after_receive() -> io::Result<()> {
        let (mut link, chip) = pair()?;
        chip.send(&name_complete(0, alice(), b"iPhone de Alice Martin"))?;
        let received = link.receive(Duration::from_secs(1))?;
        assert_eq!(
            received,
            Received::Event(Event::RemoteNameComplete {
                status: 0,
                address: alice()
            })
        );
        // Nothing of the name in what the link gives.
        assert!(!format!("{received:?}").contains("Alice"));
        let mut buffer = [0xffu8; MAX_EVENT];
        buffer[..5].copy_from_slice(b"Alice");
        decode_and_wipe(&mut buffer, 5);
        assert!(buffer.iter().all(|byte| *byte == 0));
        Ok(())
    }

    #[test]
    fn empty_read_is_an_error() -> io::Result<()> {
        let (mut link, chip) = pair()?;
        chip.send(&[])?;
        assert!(link.receive(Duration::from_secs(1)).is_err());
        Ok(())
    }

    #[test]
    fn nothing_then_malformed() -> io::Result<()> {
        let (mut link, chip) = pair()?;
        assert_eq!(link.receive(Duration::from_millis(10))?, Received::Nothing);
        chip.send(&[0x04, 0x0e])?;
        assert_eq!(link.receive(Duration::from_secs(1))?, Received::Malformed);
        Ok(())
    }

    #[test]
    fn missing_controllers() {
        let errno = |errno: rustix::io::Errno| io::Error::from(errno);
        assert_eq!(
            failure_of(&errno(rustix::io::Errno::NODEV)),
            Failure::NoController
        );
        assert_eq!(
            failure_of(&errno(rustix::io::Errno::AFNOSUPPORT)),
            Failure::NoController
        );
        assert_eq!(
            failure_of(&errno(rustix::io::Errno::PERM)),
            Failure::Controller
        );
    }
}
