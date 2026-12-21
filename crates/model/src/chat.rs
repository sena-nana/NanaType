//! Lightweight chat metadata shared by transports, settings, and the session core.

use serde::{Deserialize, Serialize};

use crate::SourceId;

/// Which live-chat messages a list shows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChatFilter {
    pub text: bool,
    pub super_chat: bool,
    pub gift: bool,
    pub member: bool,
    /// Gifts worth less than this many gold coins (1000 = ¥1) are left out;
    /// free gifts are worth nothing.
    pub min_gift_coin: u32,
}

impl Default for ChatFilter {
    fn default() -> Self {
        Self {
            text: true,
            super_chat: true,
            gift: true,
            member: true,
            min_gift_coin: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExternalMessageKind {
    Text,
    SuperChat,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExternalMessageMeta {
    pub source: SourceId,
    pub room: String,
    pub id: String,
    pub kind: ExternalMessageKind,
}
