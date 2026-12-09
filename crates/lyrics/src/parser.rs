use std::collections::BTreeMap;

use crate::model::{LyricLine, LyricWord, ParsedLyrics};

/// Parse LRC, Enhanced LRC (`<mm:ss.xx>`), NetEase YRC, or plain-text fallback.
pub fn parse_lyrics(raw: &str) -> ParsedLyrics {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return ParsedLyrics::default();
    }

    if let Some(yrc) = try_parse_yrc(trimmed) {
        return yrc;
    }

    if let Some(lrc) = try_parse_lrc(trimmed) {
        return lrc;
    }

    // Plain unsynced fallback.
    let lines = trimmed
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(|l| LyricLine {
            start_ms: 0,
            duration_ms: None,
            text: l.to_owned(),
            words: Vec::new(),
            translation: None,
            romaji: None,
        })
        .collect::<Vec<_>>();
    ParsedLyrics {
        lines,
        offset_ms: 0,
        has_word_sync: false,
        has_translation: false,
        has_romaji: false,
        plain_only: true,
    }
}

/// Merge optional translation and romaji LRC tracks onto a primary `ParsedLyrics`.
pub fn merge_tracks(
    primary: &mut ParsedLyrics,
    translation_lrc: Option<&str>,
    romaji_lrc: Option<&str>,
) {
    if primary.lines.is_empty() || primary.plain_only {
        return;
    }
    if let Some(trans) = translation_lrc.map(parse_lyrics).filter(|p| !p.plain_only) {
        for tline in trans.lines {
            if tline.text.trim().is_empty() {
                continue;
            }
            if let Some(target) = find_nearest_line_mut(&mut primary.lines, tline.start_ms, 180)
                && target.translation.is_none()
            {
                target.translation = Some(tline.text);
                primary.has_translation = true;
            }
        }
    }
    if let Some(roma) = romaji_lrc.map(parse_lyrics).filter(|p| !p.plain_only) {
        for rline in roma.lines {
            if rline.text.trim().is_empty() {
                continue;
            }
            if let Some(target) = find_nearest_line_mut(&mut primary.lines, rline.start_ms, 180)
                && target.romaji.is_none()
            {
                target.romaji = Some(rline.text);
                primary.has_romaji = true;
            }
        }
    }
}

fn find_nearest_line_mut(
    lines: &mut [LyricLine],
    target_ms: u64,
    tolerance_ms: u64,
) -> Option<&mut LyricLine> {
    let mut best: Option<(usize, u64)> = None;
    for (idx, line) in lines.iter().enumerate() {
        let diff = line.start_ms.abs_diff(target_ms);
        if diff <= tolerance_ms && best.is_none_or(|(_, best_diff)| diff < best_diff) {
            best = Some((idx, diff));
        }
    }
    best.map(|(idx, _)| &mut lines[idx])
}

/// NetEase YRC format:
/// `[12340,3450](12340,200,0)你(12540,300,0)好`
fn try_parse_yrc(raw: &str) -> Option<ParsedLyrics> {
    let mut lines = Vec::new();
    let mut has_word_sync = false;

    for raw_line in raw.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('{') {
            continue;
        }
        let Some(rest) = line.strip_prefix('[') else {
            continue;
        };
        let Some((header, body)) = rest.split_once(']') else {
            continue;
        };
        let Some((start_s, dur_s)) = header.split_once(',') else {
            continue;
        };
        let Ok(start_ms) = start_s.trim().parse::<u64>() else {
            continue;
        };
        let Ok(duration_ms) = dur_s.trim().parse::<u64>() else {
            continue;
        };
        let words = parse_yrc_words(body);
        if words.is_empty() {
            let text = body.trim().to_owned();
            lines.push(LyricLine {
                start_ms,
                duration_ms: Some(duration_ms),
                text,
                words: Vec::new(),
                translation: None,
                romaji: None,
            });
        } else {
            has_word_sync = true;
            let text = words.iter().map(|w| w.text.as_str()).collect::<String>();
            lines.push(LyricLine {
                start_ms,
                duration_ms: Some(duration_ms),
                text,
                words,
                translation: None,
                romaji: None,
            });
        }
    }

    if lines.is_empty() {
        return None;
    }
    lines.sort_by_key(|l| l.start_ms);
    Some(ParsedLyrics {
        lines,
        offset_ms: 0,
        has_word_sync,
        has_translation: false,
        has_romaji: false,
        plain_only: false,
    })
}

fn parse_yrc_words(body: &str) -> Vec<LyricWord> {
    let mut words = Vec::new();
    let mut rest = body;
    while let Some(open) = rest.find('(') {
        let after_open = &rest[open + 1..];
        let Some(close) = after_open.find(')') else {
            break;
        };
        let meta = &after_open[..close];
        let mut parts = meta.split(',');
        let Some(start_ms) = parts.next().and_then(|s| s.trim().parse::<u64>().ok()) else {
            rest = &after_open[close + 1..];
            continue;
        };
        let Some(duration_ms) = parts.next().and_then(|s| s.trim().parse::<u64>().ok()) else {
            rest = &after_open[close + 1..];
            continue;
        };
        let after_paren = &after_open[close + 1..];
        let next_open = after_paren.find('(').unwrap_or(after_paren.len());
        let text = &after_paren[..next_open];
        if !text.is_empty() {
            words.push(LyricWord {
                start_ms,
                duration_ms,
                text: text.to_owned(),
            });
        }
        rest = &after_paren[next_open..];
    }
    words
}

fn try_parse_lrc(raw: &str) -> Option<ParsedLyrics> {
    let mut offset_ms = 0i32;
    let mut grouped: BTreeMap<u64, Vec<(String, Vec<LyricWord>)>> = BTreeMap::new();
    let mut any_timestamp = false;

    for raw_line in raw.lines() {
        let mut s = raw_line.trim();
        if s.is_empty() {
            continue;
        }
        if let Some(off) = parse_offset_tag(s) {
            offset_ms = off;
            continue;
        }
        let mut stamps = Vec::new();
        while let Some(rest) = s.strip_prefix('[') {
            let Some(end) = rest.find(']') else {
                break;
            };
            let tag = &rest[..end];
            if let Some(ms) = parse_timestamp(tag) {
                stamps.push(ms);
                any_timestamp = true;
                s = &rest[end + 1..];
            } else {
                // Metadata tag like [ar:...], [ti:...]
                if stamps.is_empty() && tag.contains(':') && rest[end + 1..].trim().is_empty() {
                    s = "";
                }
                break;
            }
        }
        if stamps.is_empty() {
            continue;
        }
        let body = s.trim();
        let (clean_text, words) = parse_enhanced_lrc_words(body);
        for ts in stamps {
            grouped
                .entry(ts)
                .or_default()
                .push((clean_text.clone(), words.clone()));
        }
    }

    if !any_timestamp {
        return None;
    }

    let mut lines = Vec::new();
    let mut has_word_sync = false;
    let mut has_translation = false;

    for (start_ms, entries) in grouped {
        // Common bilingual LRC pattern: two lines sharing the exact timestamp.
        let mut non_empty = entries
            .into_iter()
            .filter(|(text, _)| !text.trim().is_empty())
            .collect::<Vec<_>>();
        if non_empty.is_empty() {
            lines.push(LyricLine {
                start_ms,
                duration_ms: None,
                text: String::new(),
                words: Vec::new(),
                translation: None,
                romaji: None,
            });
            continue;
        }
        let (primary_text, words) = non_empty.remove(0);
        if !words.is_empty() {
            has_word_sync = true;
        }
        let translation = non_empty.into_iter().next().map(|(t, _)| t);
        if translation.is_some() {
            has_translation = true;
        }
        lines.push(LyricLine {
            start_ms,
            duration_ms: None,
            text: primary_text,
            words,
            translation,
            romaji: None,
        });
    }

    // Fill inline word durations from following words / next line when enhanced LRC omitted end times.
    let len = lines.len();
    for i in 0..len {
        let next_line_start = lines.get(i + 1).map(|l| l.start_ms);
        let words = &mut lines[i].words;
        for w_idx in 0..words.len() {
            if words[w_idx].duration_ms == 0 {
                let next_start = words
                    .get(w_idx + 1)
                    .map(|w| w.start_ms)
                    .or(next_line_start)
                    .unwrap_or(words[w_idx].start_ms + 300);
                words[w_idx].duration_ms = next_start.saturating_sub(words[w_idx].start_ms).max(40);
            }
        }
    }

    Some(ParsedLyrics {
        lines,
        offset_ms,
        has_word_sync,
        has_translation,
        has_romaji: false,
        plain_only: false,
    })
}

fn parse_offset_tag(line: &str) -> Option<i32> {
    let inner = line.strip_prefix('[')?.strip_suffix(']')?;
    let val = inner
        .strip_prefix("offset:")
        .or_else(|| inner.strip_prefix("OFFSET:"))?;
    val.trim().parse::<i32>().ok()
}

/// Parse `mm:ss.xx`, `mm:ss.xxx`, `mm:ss:xx`, or `mm:ss`.
pub(crate) fn parse_timestamp(tag: &str) -> Option<u64> {
    let tag = tag.trim();
    let (min_str, rest) = tag.split_once(':')?;
    let mins: u64 = min_str.trim().parse().ok()?;
    let (sec_str, frac_ms) =
        if let Some((s, f)) = rest.split_once('.').or_else(|| rest.split_once(':')) {
            let f_trim = f.trim();
            if f_trim.is_empty() || !f_trim.chars().all(|c| c.is_ascii_digit()) {
                return None;
            }
            let val: u64 = f_trim.parse().ok()?;
            let ms = match f_trim.len() {
                1 => val * 100,
                2 => val * 10,
                3 => val,
                n => val / 10u64.pow((n - 3) as u32),
            };
            (s, ms)
        } else {
            (rest, 0)
        };
    let secs: u64 = sec_str.trim().parse().ok()?;
    if secs >= 60 {
        return None;
    }
    Some(mins * 60_000 + secs * 1_000 + frac_ms)
}

/// Parse Enhanced LRC word tags (`<mm:ss.xx>word`).
fn parse_enhanced_lrc_words(body: &str) -> (String, Vec<LyricWord>) {
    if !body.contains('<') {
        return (body.to_owned(), Vec::new());
    }
    let mut words = Vec::new();
    let mut plain = String::new();
    let mut rest = body;
    let mut active_ts: Option<u64> = None;

    while let Some(open) = rest.find('<') {
        let before = &rest[..open];
        if !before.is_empty() {
            plain.push_str(before);
            if let Some(ts) = active_ts {
                words.push(LyricWord {
                    start_ms: ts,
                    duration_ms: 0,
                    text: before.to_owned(),
                });
            }
        }
        let after_open = &rest[open + 1..];
        let Some(close) = after_open.find('>') else {
            plain.push_str(&rest[open..]);
            rest = "";
            break;
        };
        let tag = &after_open[..close];
        if let Some(ts) = parse_timestamp(tag) {
            active_ts = Some(ts);
        } else {
            plain.push('<');
            plain.push_str(tag);
            plain.push('>');
        }
        rest = &after_open[close + 1..];
    }

    if !rest.is_empty() {
        plain.push_str(rest);
        if let Some(ts) = active_ts {
            words.push(LyricWord {
                start_ms: ts,
                duration_ms: 0,
                text: rest.to_owned(),
            });
        }
    }

    if words.is_empty() {
        (plain, Vec::new())
    } else {
        (plain, words)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_standard_and_multi_timestamp_lrc_with_offset() {
        let lrc = "\
[ti:Test Song]
[ar:Nana]
[offset:-250]
[00:10.50][01:00.00]Chorus line
[00:05.00]First line
[00:10.50]副歌翻译
";
        let parsed = parse_lyrics(lrc);
        assert!(!parsed.plain_only);
        assert_eq!(parsed.offset_ms, -250);
        assert!(parsed.has_translation);
        assert_eq!(parsed.lines.len(), 3);
        assert_eq!(parsed.lines[0].start_ms, 5_000);
        assert_eq!(parsed.lines[0].text, "First line");
        assert_eq!(parsed.lines[1].start_ms, 10_500);
        assert_eq!(parsed.lines[1].text, "Chorus line");
        assert_eq!(parsed.lines[1].translation.as_deref(), Some("副歌翻译"));
        assert_eq!(parsed.lines[2].start_ms, 60_000);
    }

    #[test]
    fn parses_enhanced_lrc_words() {
        let lrc = "[00:12.00]<00:12.00>Hel<00:12.30>lo <00:12.60>world";
        let parsed = parse_lyrics(lrc);
        assert!(parsed.has_word_sync);
        assert_eq!(parsed.lines[0].text, "Hello world");
        assert_eq!(parsed.lines[0].words.len(), 3);
        assert_eq!(parsed.lines[0].words[0].start_ms, 12_000);
        assert_eq!(parsed.lines[0].words[0].duration_ms, 300);
        assert_eq!(parsed.lines[0].words[1].text, "lo ");
    }

    #[test]
    fn parses_netease_yrc_and_ignores_json_credits() {
        let yrc = r#"{"t":0,"c":[{"tx":"作词 : 某某"}]}
[1000,1500](1000,500,0)今(1500,500,0)天(2000,500,0)真好
[3000,1000](3000,1000,0)明天见"#;
        let parsed = parse_lyrics(yrc);
        assert!(parsed.has_word_sync);
        assert_eq!(parsed.lines.len(), 2);
        assert_eq!(parsed.lines[0].text, "今天真好");
        assert_eq!(parsed.lines[0].duration_ms, Some(1500));
        assert_eq!(parsed.lines[0].words.len(), 3);
        assert_eq!(parsed.lines[1].words[0].start_ms, 3000);
    }

    #[test]
    fn merges_translation_and_romaji_within_tolerance() {
        let mut primary = parse_lyrics("[00:10.00]夢ならばどれほどよかったでしょう");
        merge_tracks(
            &mut primary,
            Some("[00:10.05]如果这只是一场梦该有多好"),
            Some("[00:09.95]yume naraba dore hodo yokatta deshou"),
        );
        assert!(primary.has_translation);
        assert!(primary.has_romaji);
        assert_eq!(
            primary.lines[0].translation.as_deref(),
            Some("如果这只是一场梦该有多好")
        );
        assert_eq!(
            primary.lines[0].romaji.as_deref(),
            Some("yume naraba dore hodo yokatta deshou")
        );
    }

    #[test]
    fn unsynced_text_falls_back_to_plain_only() {
        let parsed = parse_lyrics("Line 1\nLine 2");
        assert!(parsed.plain_only);
        assert_eq!(parsed.lines.len(), 2);
    }
}
