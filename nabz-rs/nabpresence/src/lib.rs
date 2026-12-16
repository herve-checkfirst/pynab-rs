//! Welcome home (presence of the phones over Bluetooth): what
//! nabz-bt (the Bluetooth daemon), nabz (the service, `src/presence`) and
//! nabweb-rs (its card) must read and write alike. No input or output here,
//! as nabchor and nabtags: each program reads and writes its own way.
//!
//! In the code, the feature is called `presence`, and its tables and card
//! `nabpresenced` (the naming of the services of pynab).
//!
//! - [`address`]: a Bluetooth address, read strictly from the table and
//!   the socket, tolerantly from what a person types in the card;
//! - [`protocol`]: the protocol of the socket of nabz-bt
//!   (`/run/nabz-bt.sock`), one question and one answer per connection;
//! - [`warren`]: the bounds of the warren (« Garenne ») and the address of
//!   its Nostr relays, read the same way by nabz and nabweb-rs;
//! - [`settings`]: the bounds of the card, the greetings, the quiet hours;
//! - [`status`]: what nabz writes back for the card (state of a phone,
//!   problem of Bluetooth) and how long it may be kept (24 hours).

pub mod address;
pub mod protocol;
pub mod settings;
pub mod status;
pub mod warren;

pub use address::Address;
