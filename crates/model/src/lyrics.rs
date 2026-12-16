use serde::{Deserialize, Serialize};

/// Supported online lyrics sources in priority order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LyricsProvider {
    Lrclib,
    Netease,
    QqMusic,
}

impl LyricsProvider {
    pub const ALL: [Self; 3] = [Self::Lrclib, Self::Netease, Self::QqMusic];

    pub fn key(self) -> &'static str {
        match self {
            Self::Lrclib => "lrclib",
            Self::Netease => "netease",
            Self::QqMusic => "qq_music",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.key() == key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lyrics_provider_keys_and_serde_round_trip() {
        assert_eq!(LyricsProvider::ALL.len(), 3);
        for provider in LyricsProvider::ALL {
            assert_eq!(LyricsProvider::from_key(provider.key()), Some(provider));
            let json = serde_json::to_string(&provider).unwrap();
            assert_eq!(json, format!("\"{}\"", provider.key()));
            let parsed: LyricsProvider = serde_json::from_str(&json).unwrap();
            assert_eq!(parsed, provider);
        }
        assert_eq!(LyricsProvider::from_key("unknown"), None);
    }
}
