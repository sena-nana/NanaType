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

#[cfg(test)]
mod dependency_tests {
    #[test]
    fn chat_stays_below_the_session_core_and_persistent_settings() {
        let manifest = include_str!("../Cargo.toml");
        for forbidden in ["nanatype-core", "nanatype-settings"] {
            assert!(
                !manifest
                    .lines()
                    .any(|line| line.trim_start().starts_with(forbidden)),
                "nanatype-chat must not depend on {forbidden}"
            );
        }
    }
}
