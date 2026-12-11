//! Danmaku votes and song requests: what viewers type in chat, counted for
//! `chat.vote.*`, `chat.songs` and `chat.now_song.*` bindings.

use std::collections::HashMap;

/// A vote viewers answer by typing an option's number or its words.
#[derive(Debug, Clone, PartialEq)]
pub struct VoteScene {
    pub title: String,
    pub options: Vec<String>,
    pub counts: Vec<u32>,
    pub open: bool,
    /// Unix milliseconds the vote closes by itself.
    pub ends_ms: Option<u64>,
}

impl VoteScene {
    pub fn total(&self) -> u32 {
        self.counts.iter().sum()
    }

    /// Index of the option with the most votes; none while nobody voted or
    /// the top is tied.
    pub fn leader(&self) -> Option<usize> {
        let top = *self.counts.iter().max()?;
        if top == 0 || self.counts.iter().filter(|c| **c == top).count() > 1 {
            return None;
        }
        self.counts.iter().position(|c| *c == top)
    }

    pub fn remaining_ms(&self, now_unix_ms: u64) -> u64 {
        match self.ends_ms {
            Some(end) if self.open => end.saturating_sub(now_unix_ms),
            _ => 0,
        }
    }
}

/// One viewer's song request.
#[derive(Debug, Clone, PartialEq)]
pub struct SongRequest {
    pub seq: u64,
    pub song: String,
    pub user: String,
    pub avatar: Option<String>,
    pub at_ms: u64,
    /// Who asked, across platforms (`platform:uid`, or the name).
    pub user_key: String,
}

/// How song requests are taken.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SongConfig {
    pub enabled: bool,
    pub keyword: String,
    /// A viewer sending this takes back their latest request.
    pub cancel_keyword: String,
    pub per_user: u32,
    pub cap: u32,
}

impl Default for SongConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            keyword: "点歌".into(),
            cancel_keyword: "取消点歌".into(),
            per_user: 1,
            cap: 30,
        }
    }
}

/// A viewer's line, as votes and song requests read it.
pub struct ChatLine<'a> {
    pub seq: u64,
    pub user: &'a str,
    pub user_key: String,
    pub avatar: Option<String>,
    pub text: &'a str,
    pub now_ms: u64,
}

#[derive(Debug, Default)]
pub struct Interaction {
    pub vote: Option<VoteScene>,
    /// Voter → the option they chose (they may change their mind).
    voters: HashMap<String, usize>,
    pub songs: Vec<SongRequest>,
    pub now_song: Option<SongRequest>,
    pub config: SongConfig,
}

impl Interaction {
    pub fn start_vote(&mut self, title: String, options: Vec<String>, now_ms: u64, secs: u32) {
        if options.len() < 2 {
            return;
        }
        self.voters.clear();
        self.vote = Some(VoteScene {
            title,
            counts: vec![0; options.len()],
            options,
            open: true,
            ends_ms: (secs > 0).then(|| now_ms + u64::from(secs) * 1000),
        });
    }

    /// Stop counting; the result stays up.
    pub fn end_vote(&mut self) -> bool {
        match self.vote.as_mut() {
            Some(v) if v.open => {
                v.open = false;
                v.ends_ms = None;
                true
            }
            _ => false,
        }
    }

    pub fn clear_vote(&mut self) -> bool {
        self.voters.clear();
        self.vote.take().is_some()
    }

    /// Close a timed vote whose time is up.
    pub fn expire(&mut self, now_ms: u64) -> bool {
        if self
            .vote
            .as_ref()
            .is_some_and(|v| v.open && v.ends_ms.is_some_and(|end| now_ms >= end))
        {
            return self.end_vote();
        }
        false
    }

    /// Count a viewer's line; true when a vote or the queue changed.
    pub fn take(&mut self, line: ChatLine<'_>) -> bool {
        let text = line.text.trim();
        if text.is_empty() {
            return false;
        }
        self.vote_line(&line, text) || self.song_line(line, text)
    }

    fn vote_line(&mut self, line: &ChatLine<'_>, text: &str) -> bool {
        let Some(vote) = self.vote.as_mut().filter(|v| v.open) else {
            return false;
        };
        let Some(choice) = vote_choice(text, &vote.options) else {
            return false;
        };
        match self.voters.insert(line.user_key.clone(), choice) {
            Some(prev) if prev == choice => false,
            Some(prev) => {
                vote.counts[prev] = vote.counts[prev].saturating_sub(1);
                vote.counts[choice] += 1;
                true
            }
            None => {
                vote.counts[choice] += 1;
                true
            }
        }
    }

    fn song_line(&mut self, line: ChatLine<'_>, text: &str) -> bool {
        let cfg = &self.config;
        if !cfg.enabled {
            return false;
        }
        let cancel = cfg.cancel_keyword.trim();
        if !cancel.is_empty() && text == cancel {
            let Some(at) = self.songs.iter().rposition(|s| s.user_key == line.user_key) else {
                return false;
            };
            self.songs.remove(at);
            return true;
        }
        let Some(song) = song_title(text, &cfg.keyword) else {
            return false;
        };
        if self.songs.len() >= cfg.cap as usize {
            return false;
        }
        let same = |s: &SongRequest| s.song.to_lowercase() == song.to_lowercase();
        if self.songs.iter().any(same) {
            return false;
        }
        let mine = self
            .songs
            .iter()
            .filter(|s| s.user_key == line.user_key)
            .count();
        if cfg.per_user > 0 && mine >= cfg.per_user as usize {
            return false;
        }
        self.songs.push(SongRequest {
            seq: line.seq,
            song,
            user: line.user.to_owned(),
            avatar: line.avatar,
            at_ms: line.now_ms,
            user_key: line.user_key,
        });
        true
    }

    /// Play the next request: it leaves the queue and becomes `now_song`.
    pub fn next_song(&mut self) -> bool {
        if self.songs.is_empty() {
            return self.now_song.take().is_some();
        }
        self.now_song = Some(self.songs.remove(0));
        true
    }

    pub fn remove_song(&mut self, seq: u64) -> bool {
        let before = self.songs.len();
        self.songs.retain(|s| s.seq != seq);
        self.songs.len() != before
    }

    pub fn clear_songs(&mut self) -> bool {
        let changed = !self.songs.is_empty() || self.now_song.is_some();
        self.songs.clear();
        self.now_song = None;
        changed
    }
}

/// Which option `text` picks: its number (`2`, `２`, `#2`) or its words.
pub fn vote_choice(text: &str, options: &[String]) -> Option<usize> {
    let digits: String = text
        .trim_start_matches(['#', '＃'])
        .chars()
        .map(|c| match c {
            '０'..='９' => char::from_u32(c as u32 - '０' as u32 + '0' as u32).unwrap_or(c),
            c => c,
        })
        .collect();
    if let Ok(n) = digits.trim().parse::<usize>() {
        return (1..=options.len()).contains(&n).then(|| n - 1);
    }
    let lower = text.to_lowercase();
    options.iter().position(|o| o.to_lowercase() == lower)
}

/// The song in `点歌 晴天`, `点歌：晴天` or `点歌晴天`.
pub fn song_title(text: &str, keyword: &str) -> Option<String> {
    let keyword = keyword.trim();
    if keyword.is_empty() {
        return None;
    }
    let rest = text.strip_prefix(keyword)?;
    let song = rest
        .trim_start_matches(|c: char| c.is_whitespace() || matches!(c, ':' | '：' | '-' | '—'))
        .trim();
    (!song.is_empty()).then(|| song.chars().take(60).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line<'a>(seq: u64, user: &'a str, text: &'a str) -> ChatLine<'a> {
        ChatLine {
            seq,
            user,
            user_key: format!("t:{user}"),
            avatar: None,
            text,
            now_ms: 0,
        }
    }

    #[test]
    fn votes_count_once_per_viewer_and_follow_a_change_of_mind() {
        let mut i = Interaction::default();
        let opts = vec!["火锅".to_owned(), "烧烤".to_owned(), "Sushi".to_owned()];
        i.start_vote("吃什么".into(), opts, 1_000, 60);
        assert!(i.take(line(1, "a", "1")));
        assert!(i.take(line(2, "b", "２")));
        assert!(i.take(line(3, "c", "sushi")));
        assert!(!i.take(line(4, "a", "#1")), "same choice twice");
        assert!(i.take(line(5, "a", "烧烤")), "changed to 2");
        assert!(!i.take(line(6, "d", "4")), "no such option");
        assert!(!i.take(line(7, "d", "火锅好吃")), "not an option");
        let v = i.vote.as_ref().unwrap();
        assert_eq!(v.counts, [0, 2, 1]);
        assert_eq!(v.leader(), Some(1));
        assert_eq!(v.remaining_ms(31_000), 30_000);

        assert!(!i.expire(60_999));
        assert!(i.expire(61_000));
        assert!(!i.take(line(8, "e", "3")), "closed votes do not count");
        assert_eq!(i.vote.as_ref().unwrap().total(), 3);
    }

    #[test]
    fn song_requests_respect_keyword_limits_and_duplicates() {
        let mut i = Interaction::default();
        assert!(!i.take(line(1, "a", "点歌 晴天")), "off by default");
        i.config = SongConfig {
            enabled: true,
            keyword: "点歌".into(),
            per_user: 1,
            cap: 3,
            ..SongConfig::default()
        };
        assert!(i.take(line(2, "a", "点歌 晴天")));
        assert!(!i.take(line(3, "a", "点歌 稻香")), "one each");
        assert!(!i.take(line(4, "b", "点歌：晴天")), "already queued");
        assert!(i.take(line(5, "b", "点歌：稻香")));
        assert!(i.take(line(6, "c", "点歌Lemon")));
        assert!(!i.take(line(7, "d", "点歌 夜曲")), "queue full");
        assert!(!i.take(line(8, "d", "点歌")), "no title");
        assert_eq!(
            i.songs.iter().map(|s| s.song.as_str()).collect::<Vec<_>>(),
            ["晴天", "稻香", "Lemon"]
        );

        assert!(i.next_song());
        assert_eq!(i.now_song.as_ref().unwrap().song, "晴天");
        assert!(i.take(line(9, "a", "点歌 稻香2")), "a's slot is free again");
        assert!(i.remove_song(6));
        assert_eq!(i.songs.len(), 2);
        assert!(i.clear_songs());
        assert!(i.now_song.is_none());
    }

    #[test]
    fn a_viewer_can_take_back_their_latest_request() {
        let mut i = Interaction::default();
        i.config.enabled = true;
        i.config.per_user = 0;
        assert!(i.take(line(1, "a", "点歌 晴天")));
        assert!(i.take(line(2, "b", "点歌 稻香")));
        assert!(i.take(line(3, "a", "点歌 Lemon")));
        assert!(!i.take(line(4, "c", "取消点歌")));
        assert!(i.take(line(5, "a", "取消点歌")));
        let left: Vec<_> = i.songs.iter().map(|s| s.song.as_str()).collect();
        assert_eq!(left, ["晴天", "稻香"]);
    }

}
