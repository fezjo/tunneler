//! Authoritative server: rooms, lobby and the input-sequencing tick loop.

pub mod contenders;
pub mod discovery;
pub mod lan;
pub mod peers;
mod profile;
mod recordings;
pub use tunneler_room as room;
pub mod server;
pub mod signal;
pub mod tunnel;

use tunneler_core::bot::Factory;

#[cfg(feature = "ai")]
pub const AI: Option<Factory> = Some(tunneler_goodboy::brain);
#[cfg(not(feature = "ai"))]
pub const AI: Option<Factory> = None;
