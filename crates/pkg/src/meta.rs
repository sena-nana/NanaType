//! Package metadata schema, localization, and `skin.toml` schema version.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The one skin schema this app reads.
pub const SKIN_SCHEMA: u32 = 6;

/// Localized display strings keyed by BCP-47 tag (`zh-CN`, `en-US`, `ja-JP`).
pub type Localized = BTreeMap<String, String>;

pub fn localized(map: &Localized, locale: &str, fallback: &str) -> String {
    map.get(locale)
        .or_else(|| {
            let lang = locale.split('-').next().unwrap_or(locale);
            map.iter()
                .find(|(k, _)| k.split('-').next() == Some(lang))
                .map(|(_, v)| v)
        })
        .or_else(|| map.get("en-US"))
        .or_else(|| map.values().next())
        .cloned()
        .unwrap_or_else(|| fallback.to_owned())
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Meta {
    pub schema: u32,
    pub id: String,
    pub version: String,
    /// Oldest NanaType version that understands this skin.
    pub min_app: String,
    /// Id of the skin this one extends.
    pub base: Option<String>,
    pub name: Localized,
    pub description: Localized,
    pub author: String,
    pub license: String,
    pub preview: Option<String>,
    /// Picker categories: classic, streaming, game, retro, cute, elegant, minimal.
    pub tags: Vec<String>,
}

impl Default for Meta {
    fn default() -> Self {
        Self {
            schema: SKIN_SCHEMA,
            id: String::new(),
            version: "1.0.0".into(),
            min_app: "0.1.0".into(),
            base: None,
            name: Localized::new(),
            description: Localized::new(),
            author: String::new(),
            license: String::new(),
            preview: None,
            tags: Vec::new(),
        }
    }
}
