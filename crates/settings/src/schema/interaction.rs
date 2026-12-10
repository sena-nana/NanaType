//! Viewer interaction driven by danmaku: votes and song requests.

use serde::{Deserialize, Serialize};

/// Most options a vote can have (viewers type `1`…`9`).
pub const MAX_VOTE_OPTIONS: usize = 9;
/// Longest vote title, option list or song keyword kept.
pub const MAX_INTERACTION_TEXT: usize = 200;
/// Most song requests the queue can hold.
pub const MAX_SONG_QUEUE: u32 = 100;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct InteractionSettings {
    /// What the next vote asks.
    pub vote_title: String,
    /// Its options, separated by `/`, `|`, `,` or a line break.
    pub vote_options: String,
    /// Seconds a vote stays open; 0 ends it by hand.
    pub vote_secs: u32,
    /// Danmaku starting with `song_keyword` join the song queue.
    pub songs_enabled: bool,
    pub song_keyword: String,
    /// Requests one viewer may have waiting; 0 for no limit.
    pub song_per_user: u32,
    /// Longest the queue grows.
    pub song_cap: u32,
}

impl Default for InteractionSettings {
    fn default() -> Self {
        Self {
            vote_title: String::new(),
            vote_options: String::new(),
            vote_secs: 0,
            songs_enabled: false,
            song_keyword: "点歌".into(),
            song_per_user: 1,
            song_cap: 30,
        }
    }
}

impl InteractionSettings {
    /// The vote's options, cleaned up and capped.
    pub fn vote_option_list(&self) -> Vec<String> {
        split_options(&self.vote_options)
    }

    pub fn sanitize(&mut self) -> bool {
        let mut dirty = false;
        for text in [
            &mut self.vote_title,
            &mut self.vote_options,
            &mut self.song_keyword,
        ] {
            if text.chars().count() > MAX_INTERACTION_TEXT {
                *text = text.chars().take(MAX_INTERACTION_TEXT).collect();
                dirty = true;
            }
        }
        if self.vote_secs > 24 * 3600 {
            self.vote_secs = 24 * 3600;
            dirty = true;
        }
        if self.song_per_user > MAX_SONG_QUEUE {
            self.song_per_user = MAX_SONG_QUEUE;
            dirty = true;
        }
        let cap = self.song_cap.clamp(1, MAX_SONG_QUEUE);
        if cap != self.song_cap {
            self.song_cap = cap;
            dirty = true;
        }
        dirty
    }
}

/// `火锅 / 烧烤 | 寿司` → `["火锅", "烧烤", "寿司"]`.
pub fn split_options(raw: &str) -> Vec<String> {
    raw.split(['/', '|', ',', '，', '、', '\n', '／', '｜'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .take(MAX_VOTE_OPTIONS)
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_split_on_any_separator_and_cap_at_nine() {
        assert_eq!(split_options(" 火锅 / 烧烤｜寿司,, "), ["火锅", "烧烤", "寿司"]);
        assert_eq!(split_options("1/2/3/4/5/6/7/8/9/10").len(), MAX_VOTE_OPTIONS);
        let mut s = InteractionSettings {
            song_cap: 0,
            ..Default::default()
        };
        assert!(s.sanitize());
        assert_eq!(s.song_cap, 1);
    }
}
