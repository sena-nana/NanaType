//! Live chat through a running [blivechat] server, LAPLACE Event Bridge,
//! and 彗星号 client.
//!
//! [blivechat]: https://github.com/xfgryujk/blivechat

pub mod chat;
mod client;
pub mod comet;
pub mod diag;
pub mod laplace;
pub mod obs_link;
pub mod protocol;
pub mod room_link;

#[cfg(test)]
mod tests;

pub use chat::{Author, ChatEvent, Guard};
pub use client::{BliveConfig, BliveEvent, BliveHandle, BliveStatus, BliveUpdate, Join};
pub use protocol::{FatalKind, RoomKey};
