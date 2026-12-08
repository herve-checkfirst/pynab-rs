//! nabzctl: the administration of the rabbit from the command line, in
//! place of pynab_cli's scripts (see docs/nabzctl.md).
//!
//! - talking to nabd ([`rabbit`]), here or from another computer through
//!   SSH ([`host`]);
//! - the services, their logs, the volume ([`services`], [`volume`]);
//! - the backup and the restoration ([`backup`], [`restore`], in the format
//!   of [`archive`], the database by [`database`], the files by [`files`]),
//!   and the recovery of a restoration cut by a power failure
//!   ([`restore::recover`]);
//! - what they act on, and the dry runs of the tests ([`system`]).

pub mod archive;
pub mod backup;
pub mod database;
pub mod files;
pub mod host;
pub mod rabbit;
pub mod restore;
pub mod services;
pub mod system;
pub mod volume;
