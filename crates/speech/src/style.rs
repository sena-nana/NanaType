//! User style profile, edit-diff self-correction learning, history mining,
//! hotword assembly, and deterministic post-processing.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};

use nanatype_model::textmatch::{Matcher, Options as MatchOptions};
use nanatype_settings::{MAX_SPEECH_VOCAB_LIMIT, MIN_SPEECH_VOCAB_LIMIT, SpeechStyleSettings};
use serde::{Deserialize, Serialize};

use crate::{Error, Result, types::is_punct};

const PROFILE_FILE: &str = "style_profile.json";
const MAX_INJECTED_HOTWORDS: usize = 32;
const MAX_RECENT_LINES: usize = 5;
const MIN_LEARNED_HITS_TO_APPLY: u32 = 2;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LearnedReplacement {
    pub from: String,
    pub to: String,
    pub hits: u32,
    pub last_seen_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VocabEntry {
    pub term: String,
    pub hits: u32,
    pub last_seen_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SpeechStyleProfile {
    pub version: u32,
    pub learned_replacements: Vec<LearnedReplacement>,
    pub text_vocab: Vec<VocabEntry>,
    pub history_hotwords: Vec<String>,
    pub sent_period_count: u32,
    pub sent_plain_count: u32,
    pub prefer_strip_trailing_period: Option<bool>,
    #[serde(skip)]
    pub recent_lines: VecDeque<String>,
}

impl Default for SpeechStyleProfile {
    fn default() -> Self {
        Self {
            version: 1,
            learned_replacements: Vec::new(),
            text_vocab: Vec::new(),
            history_hotwords: Vec::new(),
            sent_period_count: 0,
            sent_plain_count: 0,
            prefer_strip_trailing_period: None,
            recent_lines: VecDeque::new(),
        }
    }
}

pub fn profile_path(data_dir: &Path) -> PathBuf {
    data_dir.join("speech").join(PROFILE_FILE)
}

impl SpeechStyleProfile {
    pub fn load(data_dir: &Path) -> Self {
        let path = profile_path(data_dir);
        let Ok(bytes) = std::fs::read(&path) else {
            return Self::default();
        };
        serde_json::from_slice(&bytes).unwrap_or_default()
    }

    pub fn save(&self, data_dir: &Path) -> Result<()> {
        let path = profile_path(data_dir);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| Error::detail("speech-system-error", e))?;
        }
        let tmp = path.with_extension("json.part");
        let bytes =
            serde_json::to_vec_pretty(self).map_err(|e| Error::detail("speech-system-error", e))?;
        std::fs::write(&tmp, bytes).map_err(|e| Error::detail("speech-system-error", e))?;
        if path.exists() {
            let _ = std::fs::remove_file(&path);
        }
        std::fs::rename(&tmp, &path).map_err(|e| Error::detail("speech-system-error", e))?;
        Ok(())
    }

    pub fn push_recent_line(&mut self, line: &str) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return;
        }
        if self.recent_lines.back().is_some_and(|l| l == trimmed) {
            return;
        }
        self.recent_lines.push_back(trimmed.to_owned());
        while self.recent_lines.len() > MAX_RECENT_LINES {
            self.recent_lines.pop_front();
        }
    }

    /// Enforce the configured vocabulary & rule capacity cap across stored lists.
    pub fn enforce_limits(&mut self, max_vocab: usize) -> bool {
        let cap = max_vocab.clamp(MIN_SPEECH_VOCAB_LIMIT, MAX_SPEECH_VOCAB_LIMIT);
        let mut changed = false;
        if self.learned_replacements.len() > cap {
            self.learned_replacements.sort_by(|a, b| {
                b.hits
                    .cmp(&a.hits)
                    .then_with(|| b.last_seen_ms.cmp(&a.last_seen_ms))
            });
            self.learned_replacements.truncate(cap);
            changed = true;
        }
        if self.text_vocab.len() > cap {
            self.text_vocab.sort_by(|a, b| {
                b.hits
                    .cmp(&a.hits)
                    .then_with(|| b.last_seen_ms.cmp(&a.last_seen_ms))
            });
            self.text_vocab.truncate(cap);
            changed = true;
        }
        if self.history_hotwords.len() > cap {
            self.history_hotwords.truncate(cap);
            changed = true;
        }
        changed
    }

    pub fn vocab_count(&self) -> usize {
        let mut seen = BTreeSet::new();
        for entry in &self.text_vocab {
            seen.insert(entry.term.as_str());
        }
        for hw in &self.history_hotwords {
            seen.insert(hw.as_str());
        }
        seen.len()
    }

    /// Learn personal vocabulary and trailing-punctuation habits from everyday sent text,
    /// independent of whether voice input or TTS is enabled.
    pub fn observe_sent_text(&mut self, line: &str, max_vocab: usize, now_ms: u64) -> bool {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return false;
        }
        self.push_recent_line(trimmed);

        if trimmed.ends_with('。') || (trimmed.ends_with('.') && !trimmed.ends_with("..")) {
            self.sent_period_count = self.sent_period_count.saturating_add(1);
        } else if !trimmed.ends_with(['!', '！', '?', '？', '…', '～', '~']) {
            self.sent_plain_count = self.sent_plain_count.saturating_add(1);
        }
        if self.sent_period_count + self.sent_plain_count > 1000 {
            self.sent_period_count /= 2;
            self.sent_plain_count /= 2;
        }
        self.recompute_period_preference();

        let mut line_terms = BTreeSet::new();
        for token in extract_candidate_terms(trimmed) {
            line_terms.insert(token);
        }
        for term in line_terms {
            if let Some(existing) = self.text_vocab.iter_mut().find(|e| e.term == term) {
                existing.hits = existing.hits.saturating_add(1);
                existing.last_seen_ms = now_ms;
            } else {
                self.text_vocab.push(VocabEntry {
                    term,
                    hits: 1,
                    last_seen_ms: now_ms,
                });
            }
        }
        self.enforce_limits(max_vocab);
        self.sync_hotwords_from_vocab(max_vocab);
        true
    }

    fn recompute_period_preference(&mut self) {
        let total = self.sent_period_count + self.sent_plain_count;
        self.prefer_strip_trailing_period = if total >= 10 {
            if self.sent_plain_count * 10 >= total * 7 {
                Some(true)
            } else if self.sent_period_count * 10 >= total * 7 {
                Some(false)
            } else {
                None
            }
        } else {
            None
        };
    }

    fn sync_hotwords_from_vocab(&mut self, max_vocab: usize) {
        let cap = max_vocab.clamp(MIN_SPEECH_VOCAB_LIMIT, MAX_SPEECH_VOCAB_LIMIT);
        let mut ranked: Vec<&VocabEntry> = self.text_vocab.iter().filter(|e| e.hits >= 2).collect();
        ranked.sort_by(|a, b| {
            b.hits
                .cmp(&a.hits)
                .then_with(|| b.last_seen_ms.cmp(&a.last_seen_ms))
                .then_with(|| a.term.cmp(&b.term))
        });
        self.history_hotwords = ranked
            .into_iter()
            .map(|e| e.term.clone())
            .take(cap)
            .collect();
    }

    /// Learn a small span correction when the user manually edits recognized
    /// text before sending. Full rewrites are ignored to prevent noisy rules.
    pub fn learn_from_edit(
        &mut self,
        raw_dictated: &str,
        final_sent: &str,
        max_vocab: usize,
        now_ms: u64,
    ) -> bool {
        let raw_s = raw_dictated.trim();
        let final_s = final_sent.trim();
        if raw_s.is_empty() || final_s.is_empty() || raw_s == final_s {
            return false;
        }
        let a: Vec<char> = raw_s.chars().collect();
        let b: Vec<char> = final_s.chars().collect();
        let min_len = a.len().min(b.len());
        let max_len = a.len().max(b.len());
        if min_len < 2 || max_len > 240 || max_len > min_len * 2 + 4 {
            return false;
        }

        let mut prefix = 0usize;
        while prefix < min_len && a[prefix] == b[prefix] {
            prefix += 1;
        }
        let mut suffix = 0usize;
        while suffix < (min_len - prefix) && a[a.len() - 1 - suffix] == b[b.len() - 1 - suffix] {
            suffix += 1;
        }

        let mut a_start = prefix;
        let mut a_end = a.len() - suffix;
        let mut b_start = prefix;
        let mut b_end = b.len() - suffix;

        // Expand slightly to whole ASCII words or non-empty spans for insertions/deletions.
        while a_start > 0
            && (a_start == a_end
                || b_start == b_end
                || a[a_start].is_ascii_alphanumeric()
                || b[b_start].is_ascii_alphanumeric())
            && (a[a_start - 1].is_ascii_alphanumeric() || b[b_start - 1].is_ascii_alphanumeric())
        {
            a_start -= 1;
            b_start -= 1;
        }
        while a_end < a.len()
            && b_end < b.len()
            && (a_start == a_end
                || b_start == b_end
                || a[a_end - 1].is_ascii_alphanumeric()
                || b[b_end - 1].is_ascii_alphanumeric())
            && (a[a_end].is_ascii_alphanumeric() || b[b_end].is_ascii_alphanumeric())
        {
            a_end += 1;
            b_end += 1;
        }
        if (a_start == a_end || b_start == b_end) && a_start > 0 && b_start > 0 {
            a_start -= 1;
            b_start -= 1;
        }
        if (a_start == a_end || b_start == b_end) && a_end < a.len() && b_end < b.len() {
            a_end += 1;
            b_end += 1;
        }

        let old_span: String = a[a_start..a_end].iter().collect();
        let new_span: String = b[b_start..b_end].iter().collect();
        let old_trim = old_span.trim();
        let new_trim = new_span.trim();
        if old_trim.is_empty() || new_trim.is_empty() || old_trim == new_trim {
            return false;
        }
        let old_chars = old_trim.chars().count();
        let new_chars = new_trim.chars().count();
        if old_chars > 16 || new_chars > 16 {
            return false;
        }
        if a.len() > 12 && (old_chars * 4 > a.len() * 3 && new_chars * 4 > b.len() * 3) {
            return false;
        }
        // Avoid learning pure punctuation toggles as lexical replacements.
        if old_trim.chars().all(is_punct_or_space) && new_trim.chars().all(is_punct_or_space) {
            return false;
        }

        if let Some(existing) = self
            .learned_replacements
            .iter_mut()
            .find(|r| r.from == old_trim && r.to == new_trim)
        {
            existing.hits = existing.hits.saturating_add(1);
            existing.last_seen_ms = now_ms;
        } else {
            self.learned_replacements.push(LearnedReplacement {
                from: old_trim.to_owned(),
                to: new_trim.to_owned(),
                hits: 1,
                last_seen_ms: now_ms,
            });
            self.enforce_limits(max_vocab);
        }
        true
    }

    /// Extract punctuation preferences and domain hotwords from the user's
    /// archived own lines and saved quick phrases.
    pub fn mine_history_lines(
        &mut self,
        own_lines: &[String],
        phrases: &[String],
        max_vocab: usize,
        now_ms: u64,
    ) {
        let mut period_end = 0u32;
        let mut plain_end = 0u32;
        let mut freq: BTreeMap<String, u32> = BTreeMap::new();

        for phrase in phrases {
            let trimmed = strip_bbcode_tags(phrase).trim().to_owned();
            let count = trimmed.chars().count();
            if (2..=12).contains(&count) && !trimmed.contains('\n') {
                *freq.entry(trimmed).or_insert(0) += 3;
            }
        }

        for raw in own_lines {
            let line = raw.trim();
            if line.is_empty() {
                continue;
            }
            if line.ends_with('。') || (line.ends_with('.') && !line.ends_with("..")) {
                period_end += 1;
            } else if !line.ends_with(['!', '！', '?', '？', '…', '～', '~']) {
                plain_end += 1;
            }

            for token in extract_candidate_terms(line) {
                *freq.entry(token).or_insert(0) += 1;
            }
        }

        if period_end + plain_end > 0 {
            self.sent_period_count = self.sent_period_count.max(period_end.min(500));
            self.sent_plain_count = self.sent_plain_count.max(plain_end.min(500));
            self.recompute_period_preference();
        }

        for (term, count) in freq {
            if let Some(existing) = self.text_vocab.iter_mut().find(|e| e.term == term) {
                if existing.hits < count {
                    existing.hits = count;
                }
            } else if count >= 2 {
                self.text_vocab.push(VocabEntry {
                    term,
                    hits: count,
                    last_seen_ms: now_ms,
                });
            }
        }
        self.enforce_limits(max_vocab);
        self.sync_hotwords_from_vocab(max_vocab);
    }

    /// Merge background-mined vocabulary and punctuation stats into the live
    /// profile without overwriting concurrent `learned_replacements` or `recent_lines`.
    pub fn merge_mined(&mut self, mined: &SpeechStyleProfile, max_vocab: usize) {
        if mined.sent_period_count + mined.sent_plain_count > 0 {
            self.sent_period_count = self.sent_period_count.max(mined.sent_period_count);
            self.sent_plain_count = self.sent_plain_count.max(mined.sent_plain_count);
            self.recompute_period_preference();
        }
        for entry in &mined.text_vocab {
            if let Some(existing) = self.text_vocab.iter_mut().find(|e| e.term == entry.term) {
                existing.hits = existing.hits.max(entry.hits);
                existing.last_seen_ms = existing.last_seen_ms.max(entry.last_seen_ms);
            } else {
                self.text_vocab.push(entry.clone());
            }
        }
        self.enforce_limits(max_vocab);
        self.sync_hotwords_from_vocab(max_vocab);
    }

    /// Assemble a bounded comma-separated hotword string suitable for
    /// Qwen3-ASR context biasing and domain prompts.
    pub fn build_hotwords(
        &self,
        settings: &SpeechStyleSettings,
        extra_prompt: Option<&str>,
    ) -> Option<String> {
        if !settings.enabled && extra_prompt.is_none_or(|p| p.trim().is_empty()) {
            return None;
        }
        let mut out = Vec::new();
        let mut seen = BTreeSet::new();

        let mut push_term = |raw: &str| {
            if out.len() >= MAX_INJECTED_HOTWORDS {
                return;
            }
            let cleaned: String = raw
                .trim()
                .chars()
                .filter(|&c| c != ',' && c != '\n' && c != '\r')
                .take(32)
                .collect();
            let cleaned = cleaned.trim();
            if cleaned.chars().count() < 2 {
                return;
            }
            if seen.insert(cleaned.to_lowercase()) {
                out.push(cleaned.to_owned());
            }
        };

        if let Some(prompt) = extra_prompt {
            for part in prompt.split([',', '，', ';', '；', '\n', '\r']) {
                push_term(part);
            }
        }
        if settings.enabled {
            for hw in &settings.custom_hotwords {
                push_term(hw);
            }
            for (_, to) in &settings.custom_replacements {
                push_term(to);
            }
            for rep in &self.learned_replacements {
                if rep.hits >= MIN_LEARNED_HITS_TO_APPLY {
                    push_term(&rep.to);
                }
            }
            for hw in &self.history_hotwords {
                push_term(hw);
            }
            let mut vocab: Vec<&VocabEntry> =
                self.text_vocab.iter().filter(|v| v.hits >= 2).collect();
            vocab.sort_by(|a, b| {
                b.hits
                    .cmp(&a.hits)
                    .then_with(|| b.last_seen_ms.cmp(&a.last_seen_ms))
            });
            for entry in vocab {
                push_term(&entry.term);
            }
            for line in self.recent_lines.iter().rev() {
                for term in extract_candidate_terms(line) {
                    push_term(&term);
                }
            }
        }

        (!out.is_empty()).then(|| out.join(","))
    }

    /// Apply deterministic self-correction, filler cleanup, and style
    /// normalization to recognized text.
    pub fn post_process(&self, text: &str, settings: &SpeechStyleSettings) -> String {
        let mut out = text.trim().to_owned();
        if out.is_empty() || !settings.enabled {
            return out;
        }

        if settings.clean_fillers {
            out = clean_fillers(&out);
        }

        let mut pairs: Vec<(&str, &str)> = Vec::new();
        let mut seen_keys = BTreeSet::new();
        for (from, to) in &settings.custom_replacements {
            if !from.is_empty() && seen_keys.insert(from.as_str()) {
                pairs.push((from.as_str(), to.as_str()));
            }
        }
        let mut learned: Vec<&LearnedReplacement> = self
            .learned_replacements
            .iter()
            .filter(|r| r.hits >= MIN_LEARNED_HITS_TO_APPLY && !r.from.is_empty())
            .collect();
        learned.sort_by_key(|a| std::cmp::Reverse(a.hits));
        for rep in learned {
            if seen_keys.insert(rep.from.as_str()) {
                pairs.push((rep.from.as_str(), rep.to.as_str()));
            }
        }

        if !pairs.is_empty() {
            let keys: Vec<&str> = pairs.iter().map(|(k, _)| *k).collect();
            let matcher = Matcher::new(
                keys,
                MatchOptions {
                    skip_symbols: false,
                },
            );
            let hits = matcher.find(&out);
            if !hits.is_empty() {
                let mut replaced = String::with_capacity(out.len());
                let mut cursor = 0usize;
                for hit in hits {
                    if hit.range.start < cursor {
                        continue;
                    }
                    replaced.push_str(&out[cursor..hit.range.start]);
                    replaced.push_str(pairs[hit.word].1);
                    cursor = hit.range.end;
                }
                replaced.push_str(&out[cursor..]);
                out = replaced;
            }
        }

        let strip_period = settings
            .strip_trailing_period
            .or(self.prefer_strip_trailing_period)
            .unwrap_or(false);
        if strip_period
            && ((out.ends_with('。') && !out.ends_with("。。"))
                || (out.ends_with('.') && !out.ends_with("..")))
        {
            out.pop();
        }

        out.trim().to_owned()
    }
}

fn is_punct_or_space(c: char) -> bool {
    c.is_whitespace() || is_punct(c)
}

fn clean_fillers(input: &str) -> String {
    let mut s = input.trim();
    const LEADING_FILLERS: &[&str] = &[
        "嗯，",
        "嗯、",
        "嗯,",
        "那个，",
        "那个、",
        "呃，",
        "呃、",
        "えーと、",
        "えーと ",
        "あのー、",
        "um, ",
        "uh, ",
        "Um, ",
        "Uh, ",
    ];
    loop {
        let mut stripped = false;
        for prefix in LEADING_FILLERS {
            if let Some(rest) = s.strip_prefix(prefix) {
                s = rest.trim_start();
                stripped = true;
                break;
            }
        }
        if !stripped {
            break;
        }
    }

    // Collapse conservative 3+ identical non-ASCII character stutters (`我我我觉得` -> `我觉得`).
    collapse_triple_cjk_stutters(s)
}

fn collapse_triple_cjk_stutters(original: &str) -> String {
    let chars: Vec<char> = original.chars().collect();
    let mut out = String::with_capacity(original.len());
    let mut i = 0usize;
    while i < chars.len() {
        let ch = chars[i];
        let mut j = i + 1;
        while j < chars.len() && chars[j] == ch {
            j += 1;
        }
        let count = j - i;
        if count >= 3 && !ch.is_ascii() && !is_punct_or_space(ch) {
            out.push(ch);
        } else {
            for &c in &chars[i..j] {
                out.push(c);
            }
        }
        i = j;
    }
    out
}

fn strip_bbcode_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '[' => in_tag = true,
            ']' if in_tag => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out
}

fn extract_candidate_terms(line: &str) -> Vec<String> {
    let mut terms = Vec::new();
    let mut ascii_buf = String::new();
    let mut kata_buf = String::new();

    let flush_ascii = |buf: &mut String, out: &mut Vec<String>| {
        if (3..=24).contains(&buf.len())
            && !buf.bytes().all(|b| b.is_ascii_digit())
            && !is_common_stopword(buf)
        {
            out.push(std::mem::take(buf));
        } else {
            buf.clear();
        }
    };
    let flush_kata = |buf: &mut String, out: &mut Vec<String>| {
        if buf.chars().count() >= 2 && buf.chars().count() <= 16 {
            out.push(std::mem::take(buf));
        } else {
            buf.clear();
        }
    };

    for ch in line.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
            flush_kata(&mut kata_buf, &mut terms);
            ascii_buf.push(ch);
        } else if is_katakana(ch) {
            flush_ascii(&mut ascii_buf, &mut terms);
            kata_buf.push(ch);
        } else {
            flush_ascii(&mut ascii_buf, &mut terms);
            flush_kata(&mut kata_buf, &mut terms);
        }
    }
    flush_ascii(&mut ascii_buf, &mut terms);
    flush_kata(&mut kata_buf, &mut terms);
    terms
}

fn is_katakana(c: char) -> bool {
    ('\u{30A0}'..='\u{30FF}').contains(&c) || c == 'ー'
}

fn is_common_stopword(w: &str) -> bool {
    matches!(
        w.to_ascii_lowercase().as_str(),
        "the"
            | "and"
            | "for"
            | "that"
            | "this"
            | "with"
            | "you"
            | "are"
            | "but"
            | "not"
            | "have"
            | "from"
            | "they"
            | "was"
            | "what"
            | "all"
            | "can"
            | "just"
            | "like"
            | "http"
            | "https"
            | "www"
            | "com"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edit_diff_learns_small_correction_and_ignores_rewrites() {
        let mut p = SpeechStyleProfile::default();
        assert!(!p.learn_from_edit("今天天气真好", "今天天气真好", 200, 1));
        assert!(p.learn_from_edit("今天看纳纳打字机", "今天看NanaType", 200, 2));
        assert_eq!(p.learned_replacements.len(), 1);
        assert_eq!(p.learned_replacements[0].from, "纳纳打字机");
        assert_eq!(p.learned_replacements[0].to, "NanaType");
        assert_eq!(p.learned_replacements[0].hits, 1);

        // Second confirmation promotes hits to 2 so post_process applies it.
        assert!(p.learn_from_edit("打开纳纳打字机设置", "打开NanaType设置", 200, 3));
        assert_eq!(p.learned_replacements[0].hits, 2);

        // Full unrelated rewrite is ignored.
        assert!(!p.learn_from_edit(
            "大家好今天我们来玩一款新的RPG游戏吧",
            "晚上好，先去喝口水再回来",
            200,
            4
        ));
        assert_eq!(p.learned_replacements.len(), 1);
    }

    #[test]
    fn mines_history_period_preference_and_hotwords() {
        let mut p = SpeechStyleProfile::default();
        let lines: Vec<String> = (0..12)
            .map(|i| format!("今天用 NanaType 在 OBS 直播间聊 マイクラ #{i}"))
            .collect();
        let phrases = vec!["[b]晚安[/b]".to_string(), "VTube Studio".to_string()];
        p.mine_history_lines(&lines, &phrases, 200, 100);

        assert_eq!(p.prefer_strip_trailing_period, Some(true));
        assert!(p.history_hotwords.iter().any(|w| w == "NanaType"));
        assert!(p.history_hotwords.iter().any(|w| w == "OBS"));
        assert!(p.history_hotwords.iter().any(|w| w == "マイクラ"));
        assert!(p.history_hotwords.iter().any(|w| w == "VTube Studio"));
    }

    #[test]
    fn observes_text_style_without_voice_and_enforces_vocab_limit() {
        let mut p = SpeechStyleProfile::default();
        for i in 0..30u64 {
            assert!(p.observe_sent_text(
                &format!("用 SteamDeck 测试 AlphaTerm{i} 和 NanaType"),
                25,
                i + 1
            ));
        }
        assert_eq!(p.prefer_strip_trailing_period, Some(true));
        assert!(p.text_vocab.len() <= 25);
        assert!(p.history_hotwords.len() <= 25);
        assert!(
            p.text_vocab
                .iter()
                .any(|e| e.term == "NanaType" && e.hits >= 2)
        );

        // Lowering limit prunes down strictly while preserving high-frequency terms.
        assert!(p.enforce_limits(20));
        assert!(p.text_vocab.len() <= 20);
        assert!(p.history_hotwords.len() <= 20);
        assert!(p.text_vocab.iter().any(|e| e.term == "NanaType"));
    }

    #[test]
    fn post_process_applies_fillers_replacements_and_period_style() {
        let mut p = SpeechStyleProfile {
            prefer_strip_trailing_period: Some(true),
            ..Default::default()
        };
        p.learned_replacements.push(LearnedReplacement {
            from: "纳纳打字机".into(),
            to: "NanaType".into(),
            hits: 2,
            last_seen_ms: 10,
        });
        p.learned_replacements.push(LearnedReplacement {
            from: "未确认".into(),
            to: "不会生效".into(),
            hits: 1,
            last_seen_ms: 10,
        });

        let settings = SpeechStyleSettings {
            custom_replacements: vec![("欧比艾斯".into(), "OBS".into())],
            ..SpeechStyleSettings::default()
        };

        let out = p.post_process(
            "那个，我我我觉得欧比艾斯和纳纳打字机很好用，未确认。",
            &settings,
        );
        assert_eq!(out, "我觉得OBS和NanaType很好用，未确认");

        let keep_period = SpeechStyleSettings {
            strip_trailing_period: Some(false),
            ..settings
        };
        assert_eq!(p.post_process("看看谢谢。", &keep_period), "看看谢谢。");
    }

    #[test]
    fn builds_bounded_comma_separated_hotwords() {
        let mut p = SpeechStyleProfile {
            history_hotwords: vec!["OBS".into(), "NanaType".into()],
            ..Default::default()
        };
        p.push_recent_line("刚才用 VTube Studio 调了表情");
        let settings = SpeechStyleSettings {
            custom_hotwords: vec!["NanaType".into(), "Bilibili".into()],
            ..SpeechStyleSettings::default()
        };
        let hw = p
            .build_hotwords(&settings, Some("Steam, Minecraft"))
            .unwrap();
        assert_eq!(hw, "Steam,Minecraft,NanaType,Bilibili,OBS,VTube,Studio");
    }

    #[test]
    fn empty_history_keeps_observed_period_preference_and_merge_preserves_live_edits() {
        let mut p = SpeechStyleProfile::default();
        for i in 0..12u64 {
            p.observe_sent_text(&format!("测试消息 {i}"), 200, i + 1);
        }
        assert_eq!(p.prefer_strip_trailing_period, Some(true));
        assert_eq!(p.sent_plain_count, 12);

        // Mining with empty archived lines must not wipe out learned period counts.
        p.mine_history_lines(&[], &[], 200, 50);
        assert_eq!(p.prefer_strip_trailing_period, Some(true));
        assert_eq!(p.sent_plain_count, 12);

        // Simulate concurrent edit learning & recent line while background mining ran.
        assert!(p.learn_from_edit("纳纳", "Nana", 200, 60));
        p.push_recent_line("刚才直播间的台词");

        let mut mined = SpeechStyleProfile::default();
        mined.mine_history_lines(
            &["使用 OBS 推流".into(), "打开 OBS 录制".into()],
            &[],
            200,
            40,
        );
        p.merge_mined(&mined, 200);

        assert_eq!(p.learned_replacements.len(), 1);
        assert_eq!(p.learned_replacements[0].to, "Nana");
        assert_eq!(
            p.recent_lines.back().map(String::as_str),
            Some("刚才直播间的台词")
        );
        assert!(p.history_hotwords.iter().any(|w| w == "OBS"));
    }
}
