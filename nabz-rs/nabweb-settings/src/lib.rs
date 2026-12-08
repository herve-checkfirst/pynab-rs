//! The settings of nabweb-rs that nabzctl shares, without input nor
//! output: the paths of the data, of the secret key and of the password
//! ([`Settings`]), the database of nabz ([`DATABASE`], [`DATABASE_ROLE`]),
//! the folders of the third-party applications ([`NABZ_APPLIS_DIR`],
//! [`ExternalPaths`]) and the tool of the speaker volume ([`volume`]).

mod external;
mod settings;
pub mod volume;

pub use external::ExternalPaths;
pub use settings::Settings;

/// The third-party applications delivered with nabz, `<name>/`.
pub const NABZ_APPLIS_DIR: &str = "/opt/nabz/applis";

/// The database of nabz (that of pynab, kept by the migration to nabz).
pub const DATABASE: &str = "pynab";
/// The role that owns it, as which nabz, nabweb-rs and nabd-rs connect.
pub const DATABASE_ROLE: &str = "pynab";
/// The folder of the socket of PostgreSQL on the rabbit.
pub const DATABASE_SOCKET: &str = "/var/run/postgresql";
