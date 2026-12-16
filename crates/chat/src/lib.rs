//! Live chat access (blivechat, LAPLACE Event Bridge, 彗星号, Twitch),
//! unified chat message models, filtering, and bounded chat image caching.

#![forbid(unsafe_code)]

pub mod assets;
pub mod blive;
pub mod diag;
pub mod message;
pub mod twitch;

pub use assets::ChatAssetPool;
pub use message::{ChatKind, ChatMessage, Platform, paid_color, super_chat_color};
