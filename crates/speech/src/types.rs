//! Shared ASR audio, timing, and text primitives.

pub const SAMPLE_RATE: usize = 16_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimedWord {
    pub text: String,
    pub start_ms: u64,
    pub end_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimedSegment {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
    pub words: Vec<TimedWord>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VadChunk {
    pub offset_ms: u64,
    pub samples: Vec<f32>,
}

pub fn is_punct(c: char) -> bool {
    c.is_ascii_punctuation()
        || matches!(
            c,
            '，' | '。'
                | '、'
                | '！'
                | '？'
                | '：'
                | '；'
                | '（'
                | '）'
                | '「'
                | '」'
                | '…'
                | '～'
        )
}

/// Merge token fragments into clean timed word/character spans.
pub fn merge_token_spans(tokens: &[(String, u64, u64)]) -> Vec<TimedWord> {
    let mut out: Vec<TimedWord> = Vec::new();
    for (raw, start_ms, end_ms) in tokens {
        let trimmed = raw.trim();
        if trimmed.is_empty() || (trimmed.starts_with('[') && trimmed.ends_with(']')) {
            continue;
        }
        let end = (*end_ms).max(*start_ms + 20);
        let starts_space = raw.starts_with(' ');
        if !starts_space
            && let Some(prev) = out.last_mut()
            && prev.text.is_ascii()
            && trimmed.is_ascii()
            && !prev.text.ends_with(|c: char| c.is_ascii_punctuation())
            && !trimmed.starts_with(|c: char| c.is_ascii_punctuation())
        {
            prev.text.push_str(trimmed);
            prev.end_ms = prev.end_ms.max(end);
            continue;
        }
        out.push(TimedWord {
            text: trimmed.to_owned(),
            start_ms: *start_ms,
            end_ms: end,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_span_merger_skips_special_tokens_and_joins_subwords() {
        let tokens = vec![
            ("[_BEG_]".into(), 0, 0),
            (" Hello".into(), 100, 300),
            (" world".into(), 300, 600),
            ("!".into(), 600, 700),
            ("你好".into(), 800, 1200),
        ];
        let words = merge_token_spans(&tokens);
        assert_eq!(words.len(), 4);
        assert_eq!(words[0].text, "Hello");
        assert_eq!(words[1].text, "world");
        assert_eq!(words[2].text, "!");
        assert_eq!(words[3].text, "你好");
    }
}
