use std::fs;
use std::path::Path;

use crate::model::{LyricCandidate, LyricSource, TrackMeta, normalize_query_text};
use crate::parser::parse_lyrics;

const MAX_LRC_BYTES: u64 = 2 * 1024 * 1024;

pub fn load_manual_file(path: &Path, track: &TrackMeta) -> Option<LyricCandidate> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_LRC_BYTES {
        return None;
    }
    let text = fs::read_to_string(path).ok()?;
    let parsed = parse_lyrics(&text);
    if parsed.lines.is_empty() {
        return None;
    }
    let has_synced = !parsed.plain_only;
    Some(LyricCandidate {
        id: format!("manual:{}", path.display()),
        source: LyricSource::ManualFile,
        title: track.title.clone(),
        artist: track.artist.clone(),
        album: track.album.clone(),
        duration_ms: track.duration_ms,
        has_synced,
        has_word_sync: parsed.has_word_sync,
        has_translation: parsed.has_translation,
        has_romaji: parsed.has_romaji,
        cover_url: None,
        lyrics: parsed,
    })
}

pub fn search_local_dir(dir: &Path, track: &TrackMeta) -> Vec<LyricCandidate> {
    if !dir.is_dir() {
        return Vec::new();
    }
    let title = sanitize_filename(&track.title);
    let artist = sanitize_filename(&track.artist);
    let norm_title = sanitize_filename(&normalize_query_text(&track.title));
    let norm_artist = sanitize_filename(&normalize_query_text(&track.artist));

    let mut candidate_stems = Vec::new();
    for (t, a) in [(&title, &artist), (&norm_title, &norm_artist)] {
        if t.is_empty() {
            continue;
        }
        if !a.is_empty() {
            candidate_stems.push(format!("{a} - {t}"));
            candidate_stems.push(format!("{t} - {a}"));
            candidate_stems.push(format!("{a}-{t}"));
            candidate_stems.push(format!("{t}-{a}"));
        }
        candidate_stems.push(t.clone());
    }

    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase());
        if !matches!(ext.as_deref(), Some("lrc" | "txt")) {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let stem_norm = sanitize_filename(stem).to_ascii_lowercase();
        let matched = candidate_stems
            .iter()
            .any(|cand| cand.to_ascii_lowercase() == stem_norm);
        if !matched {
            continue;
        }
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        if meta.len() > MAX_LRC_BYTES {
            continue;
        }
        let Ok(raw) = fs::read_to_string(&path) else {
            continue;
        };
        let parsed = parse_lyrics(&raw);
        if parsed.lines.is_empty() {
            continue;
        }
        let has_synced = !parsed.plain_only;
        out.push(LyricCandidate {
            id: format!("local:{}", path.display()),
            source: LyricSource::LocalFolder,
            title: track.title.clone(),
            artist: track.artist.clone(),
            album: track.album.clone(),
            duration_ms: track.duration_ms,
            has_synced,
            has_word_sync: parsed.has_word_sync,
            has_translation: parsed.has_translation,
            has_romaji: parsed.has_romaji,
            cover_url: None,
            lyrics: parsed,
        });
    }
    out
}

fn sanitize_filename(input: &str) -> String {
    input
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            _ => c,
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}
