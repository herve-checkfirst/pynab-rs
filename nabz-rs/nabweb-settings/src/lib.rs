//! The settings of nabweb-rs that nabzctl shares, without input or
//! output: the paths of the data, of the secret key and of the password
//! ([`Settings`]), the database of nabz ([`DATABASE`], [`DATABASE_ROLE`]),
//! the folders of the third-party applications ([`NABZ_APPLIS_DIR`],
//! [`ExternalPaths`]) and the tool of the speaker volume ([`volume`]). One
//! reading of files, shared with nabz: the time zone of the rabbit
//! ([`rabbit_zone`]). Also shared with nabz, the rule of the sleep of the
//! rabbit ([`sleep`]), which addresses can be reached on the Internet
//! and which are the rabbit itself ([`address`]), texts compared without
//! case nor accents and names joined in a sentence ([`text`]), the days of
//! the birthdays and of the anniversaries of a wedding ([`calendar`]), the languages of the LibriVox catalogue
//! ([`librivox`]), the rules of the radios and of their directory
//! ([`radios`]), the secrets of the automations ([`secret`]) and what
//! became of their last send ([`automations`]), and how long a request of
//! a card waits for nabz ([`CARD_REQUEST_VALIDITY`]).

pub mod address;
pub mod automations;
pub mod calendar;
mod external;
pub mod librivox;
pub mod radios;
pub mod secret;
mod settings;
pub mod sleep;
pub mod text;
pub mod volume;
mod zone;

pub use external::ExternalPaths;
pub use settings::{STUN_SERVER, Settings};
pub use zone::{TIMEZONE_FILE, rabbit_zone};

/// A button of a card that asks nabz (« Send a test », « Listen »: a time
/// in the row, then SIGUSR1) is served within this, or never: the card no
/// longer waits for an older request.
pub const CARD_REQUEST_VALIDITY: std::time::Duration = std::time::Duration::from_secs(15);

/// The third-party applications delivered with nabz, `<name>/`.
pub const NABZ_APPLIS_DIR: &str = "/opt/nabz/applis";

/// The database of nabz (that of pynab, kept by the migration to nabz).
pub const DATABASE: &str = "pynab";
/// The role that owns it, as which nabz, nabweb-rs and nabd-rs connect.
pub const DATABASE_ROLE: &str = "pynab";
/// The folder of the socket of PostgreSQL on the rabbit.
pub const DATABASE_SOCKET: &str = "/var/run/postgresql";
