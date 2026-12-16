//! Viewer interaction and stream widgets: danmaku votes, song requests,
//! keyword counters, a counter, a countdown, a to-do list and captions.

use serde::{Deserialize, Serialize};

/// Most options a vote can have (viewers type `1`…`9`).
pub const MAX_VOTE_OPTIONS: usize = 9;
/// Longest vote title, option list or song keyword kept.
pub const MAX_INTERACTION_TEXT: usize = 200;
/// Most song requests the queue can hold.
pub const MAX_SONG_QUEUE: u32 = 100;
/// Most keywords counted in chat.
pub const MAX_KEYWORDS: usize = 8;
/// Most to-do items kept.
pub const MAX_TODOS: usize = 30;
/// Longest to-do item, counter label or countdown label.
pub const MAX_LABEL: usize = 60;
/// Longest countdown, in seconds (24 hours).
pub const MAX_COUNTDOWN_SECS: u32 = 24 * 3600;

/// One line of the on-stream to-do list.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TodoItem {
    pub text: String,
    pub done: bool,
}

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
    /// A viewer sending this takes back their latest request.
    pub song_cancel_keyword: String,
    /// Words counted in danmaku, separated by `,` or `/`.
    pub keywords: String,
    /// What the counter counts (deaths, wins…).
    pub counter_label: String,
    pub counter_value: i64,
    pub countdown_label: String,
    /// Length of the countdown.
    pub countdown_secs: u32,
    pub todos: Vec<TodoItem>,
    /// Seconds a dictated caption stays after the last word.
    pub caption_secs: u32,
}

impl Default for InteractionSettings {
    fn default() -> Self {
        Self {
            vote_title: String::new(),
            vote_options: String::new(),
            vote_secs: 0,
            songs_enabled: false,
            song_keyword: String::new(),
            song_per_user: 1,
            song_cap: 30,
            song_cancel_keyword: String::new(),
            keywords: String::new(),
            counter_label: String::new(),
            counter_value: 0,
            countdown_label: String::new(),
            countdown_secs: 300,
            todos: Vec::new(),
            caption_secs: 6,
        }
    }
}

impl InteractionSettings {
    /// The vote's options, cleaned up and capped.
    pub fn vote_option_list(&self) -> Vec<String> {
        split_options(&self.vote_options)
    }

    /// Move the counter by `by`, keeping it in range.
    pub fn bump_counter(&mut self, by: i64) {
        self.counter_value = self
            .counter_value
            .saturating_add(by)
            .clamp(-999_999, 999_999);
    }

    /// The words counted in chat, cleaned up and capped.
    pub fn keyword_list(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for word in split_options(&self.keywords) {
            if !out.iter().any(|w| w.to_lowercase() == word.to_lowercase()) {
                out.push(word);
            }
        }
        out.truncate(MAX_KEYWORDS);
        out
    }

    pub fn sanitize(&mut self) -> bool {
        let mut dirty = false;
        for text in [
            &mut self.vote_title,
            &mut self.vote_options,
            &mut self.song_keyword,
            &mut self.song_cancel_keyword,
            &mut self.keywords,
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
        for text in [&mut self.counter_label, &mut self.countdown_label] {
            dirty |= cap_chars(text, MAX_LABEL);
        }
        let before = self.todos.len();
        self.todos.retain(|t| !t.text.trim().is_empty());
        dirty |= self.todos.len() != before;
        if self.todos.len() > MAX_TODOS {
            self.todos.truncate(MAX_TODOS);
            dirty = true;
        }
        for t in &mut self.todos {
            dirty |= cap_chars(&mut t.text, MAX_LABEL);
        }
        if self.countdown_secs > MAX_COUNTDOWN_SECS {
            self.countdown_secs = MAX_COUNTDOWN_SECS;
            dirty = true;
        }
        if self.caption_secs > 60 {
            self.caption_secs = 60;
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

fn cap_chars(text: &mut String, max: usize) -> bool {
    if text.chars().count() > max {
        *text = text.chars().take(max).collect();
        true
    } else {
        false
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
        assert_eq!(
            split_options(" 火锅 / 烧烤｜寿司,, "),
            ["火锅", "烧烤", "寿司"]
        );
        assert_eq!(
            split_options("1/2/3/4/5/6/7/8/9/10").len(),
            MAX_VOTE_OPTIONS
        );
        let mut s = InteractionSettings {
            song_cap: 0,
            ..Default::default()
        };
        assert!(s.sanitize());
        assert_eq!(s.song_cap, 1);
    }

    #[test]
    fn keywords_drop_repeats_and_blank_todos_go() {
        let mut s = InteractionSettings {
            keywords: "草, www / 草 ，666".into(),
            todos: vec![
                TodoItem {
                    text: "  ".into(),
                    done: false,
                },
                TodoItem {
                    text: "打 Boss".into(),
                    done: true,
                },
            ],
            ..Default::default()
        };
        assert_eq!(s.keyword_list(), ["草", "www", "666"]);
        s.sanitize();
        assert_eq!(s.todos.len(), 1);
    }
}
