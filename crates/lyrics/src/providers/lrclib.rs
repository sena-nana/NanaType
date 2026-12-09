use serde::Deserialize;
use url::Url;

use crate::model::{LyricCandidate, LyricSource, TrackMeta, normalize_query_text};
use crate::parser::parse_lyrics;

const MAX_BODY_BYTES: u64 = 1024 * 1024;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LrclibRecord {
    id: u64,
    #[serde(default)]
    track_name: String,
    #[serde(default)]
    artist_name: String,
    #[serde(default)]
    album_name: String,
    #[serde(default)]
    duration: Option<f64>,
    #[serde(default)]
    synced_lyrics: Option<String>,
    #[serde(default)]
    plain_lyrics: Option<String>,
}

pub fn search(agent: &ureq::Agent, track: &TrackMeta) -> Result<Vec<LyricCandidate>, String> {
    let title = normalize_query_text(&track.title);
    let artist = normalize_query_text(&track.artist);
    if title.is_empty() {
        return Ok(Vec::new());
    }

    let mut candidates = Vec::new();

    // 1. Exact get endpoint when artist & duration are known.
    if !artist.is_empty()
        && let Ok(mut url) = Url::parse("https://lrclib.net/api/get")
    {
        {
            let mut pairs = url.query_pairs_mut();
            pairs.append_pair("track_name", &title);
            pairs.append_pair("artist_name", &artist);
            if !track.album.trim().is_empty() {
                pairs.append_pair("album_name", track.album.trim());
            }
            if let Some(dur_ms) = track.duration_ms {
                let secs = (dur_ms as f64 / 1000.0).round() as u64;
                if secs > 0 {
                    pairs.append_pair("duration", &secs.to_string());
                }
            }
        }
        if let Ok(rec) = get_json::<LrclibRecord>(agent, url.as_str())
            && let Some(c) = into_candidate(rec)
        {
            candidates.push(c);
        }
    }

    // 2. Search endpoint for broader fuzzy candidates.
    if let Ok(mut url) = Url::parse("https://lrclib.net/api/search") {
        {
            let mut pairs = url.query_pairs_mut();
            pairs.append_pair("track_name", &title);
            if !artist.is_empty() {
                pairs.append_pair("artist_name", &artist);
            }
        }
        match get_json::<Vec<LrclibRecord>>(agent, url.as_str()) {
            Ok(records) => {
                for rec in records.into_iter().take(6) {
                    if let Some(c) = into_candidate(rec)
                        && !candidates.iter().any(|existing| existing.id == c.id)
                    {
                        candidates.push(c);
                    }
                }
            }
            Err(e) if candidates.is_empty() => return Err(e),
            Err(_) => {}
        }
    }

    Ok(candidates)
}

fn get_json<T: serde::de::DeserializeOwned>(agent: &ureq::Agent, url: &str) -> Result<T, String> {
    let mut resp = agent.get(url).call().map_err(|e| e.to_string())?;
    let bytes = resp
        .body_mut()
        .with_config()
        .limit(MAX_BODY_BYTES)
        .read_to_vec()
        .map_err(|e| e.to_string())?;
    serde_json::from_slice(&bytes).map_err(|e| e.to_string())
}

fn into_candidate(rec: LrclibRecord) -> Option<LyricCandidate> {
    let (raw, is_synced) = if let Some(s) = rec.synced_lyrics.filter(|s| !s.trim().is_empty()) {
        (s, true)
    } else {
        (rec.plain_lyrics.filter(|s| !s.trim().is_empty())?, false)
    };
    let parsed = parse_lyrics(&raw);
    if parsed.lines.is_empty() {
        return None;
    }
    let has_synced = is_synced && !parsed.plain_only;
    Some(LyricCandidate {
        id: format!("lrclib:{}", rec.id),
        source: LyricSource::Lrclib,
        title: rec.track_name,
        artist: rec.artist_name,
        album: rec.album_name,
        duration_ms: rec
            .duration
            .filter(|d| d.is_finite() && *d > 0.0)
            .map(|d| (d * 1000.0).round() as u64),
        has_synced,
        has_word_sync: parsed.has_word_sync,
        has_translation: parsed.has_translation,
        has_romaji: parsed.has_romaji,
        cover_url: None,
        lyrics: parsed,
    })
}
