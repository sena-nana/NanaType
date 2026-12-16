use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use nanatype_platform::cache::DiskCache;
use serde::{Deserialize, Serialize};

use crate::model::{LyricCandidate, TrackKey};

const CACHE_TTL_MS: u64 = 30 * 24 * 60 * 60 * 1_000;
const LYRICS_CACHE_MAX_BYTES: u64 = 64 * 1024 * 1024;
const MAX_TRACK_OVERRIDES: usize = 2_000;
const OVERRIDES_FILE: &str = "lyrics-tracks.json";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TrackOverride {
    pub offset_ms: i32,
    pub selected_candidate_id: Option<String>,
    pub manual_lrc_path: Option<String>,
    pub updated_at_ms: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct OverrideStore {
    tracks: BTreeMap<String, TrackOverride>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedTrackLyrics {
    saved_at_ms: u64,
    candidates: Vec<LyricCandidate>,
}

pub fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

pub struct LyricsStore {
    cache: DiskCache,
    overrides_path: PathBuf,
    overrides: OverrideStore,
}

impl LyricsStore {
    pub fn load(config_dir: &Path, cache_dir: &Path) -> Self {
        let lyrics_cache = DiskCache::new(
            cache_dir.join("lyrics"),
            LYRICS_CACHE_MAX_BYTES,
            Some(Duration::from_millis(CACHE_TTL_MS)),
        );
        let overrides_path = config_dir.join(OVERRIDES_FILE);
        let overrides = fs::read(&overrides_path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<OverrideStore>(&bytes).ok())
            .unwrap_or_default();
        Self {
            cache: lyrics_cache,
            overrides_path,
            overrides,
        }
    }

    pub fn get_override(&self, key: &TrackKey) -> TrackOverride {
        self.overrides
            .tracks
            .get(&key.hash)
            .cloned()
            .unwrap_or_default()
    }

    pub fn update_override(
        &mut self,
        key: &TrackKey,
        f: impl FnOnce(&mut TrackOverride),
    ) -> TrackOverride {
        let entry = self.overrides.tracks.entry(key.hash.clone()).or_default();
        f(entry);
        entry.updated_at_ms = now_unix_ms();
        let result = entry.clone();
        self.prune_overrides();
        self.save_overrides();
        result
    }

    fn prune_overrides(&mut self) {
        self.overrides.tracks.retain(|_, v| {
            v.offset_ms != 0 || v.selected_candidate_id.is_some() || v.manual_lrc_path.is_some()
        });
        while self.overrides.tracks.len() > MAX_TRACK_OVERRIDES {
            let oldest = self
                .overrides
                .tracks
                .iter()
                .min_by_key(|(_, v)| v.updated_at_ms)
                .map(|(k, _)| k.clone());
            if let Some(k) = oldest {
                self.overrides.tracks.remove(&k);
            } else {
                break;
            }
        }
    }

    fn save_overrides(&self) {
        let Ok(bytes) = serde_json::to_vec_pretty(&self.overrides) else {
            return;
        };
        let _ = nanatype_platform::fs::write_atomic_to(&self.overrides_path, &bytes);
    }

    fn cache_key(key: &TrackKey) -> String {
        format!("{}.json", key.hash)
    }

    pub fn load_cached(&self, key: &TrackKey) -> Option<Vec<LyricCandidate>> {
        let cache_key = Self::cache_key(key);
        let bytes = self.cache.get(&cache_key).ok()??;
        let cached: CachedTrackLyrics = serde_json::from_slice(&bytes).ok()?;
        if now_unix_ms().saturating_sub(cached.saved_at_ms) > CACHE_TTL_MS {
            let _ = self.cache.remove(&cache_key);
            return None;
        }
        Some(cached.candidates)
    }

    pub fn save_cached(&self, key: &TrackKey, candidates: &[LyricCandidate]) {
        if candidates.is_empty() {
            return;
        }
        let payload = CachedTrackLyrics {
            saved_at_ms: now_unix_ms(),
            candidates: candidates.to_vec(),
        };
        let Ok(bytes) = serde_json::to_vec(&payload) else {
            return;
        };
        if let Err(e) = self.cache.put(&Self::cache_key(key), &bytes) {
            nanatype_diag::report!(crate::diag::CACHE_FAILED; "cache write: {e}");
        }
    }

    pub fn clear_cache(&self) -> Result<(), String> {
        self.cache.clear().map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{LyricSource, ParsedLyrics, TrackMeta};

    #[test]
    fn cache_and_track_overrides_round_trip() {
        let tmp = tempfile::tempdir().unwrap();
        let mut store = LyricsStore::load(tmp.path(), tmp.path());
        let track = TrackMeta {
            title: "Song A".into(),
            artist: "Artist B".into(),
            album: String::new(),
            duration_ms: Some(180_000),
        };
        let key = track.key();
        store.update_override(&key, |o| {
            o.offset_ms = 200;
            o.selected_candidate_id = Some("lrclib:1".into());
        });

        let candidate = LyricCandidate {
            id: "lrclib:1".into(),
            source: LyricSource::Lrclib,
            title: "Song A".into(),
            artist: "Artist B".into(),
            album: String::new(),
            duration_ms: Some(180_000),
            has_synced: true,
            has_word_sync: false,
            has_translation: false,
            has_romaji: false,
            cover_url: None,
            lyrics: ParsedLyrics::default(),
        };
        store.save_cached(&key, std::slice::from_ref(&candidate));

        let reloaded = LyricsStore::load(tmp.path(), tmp.path());
        let ov = reloaded.get_override(&key);
        assert_eq!(ov.offset_ms, 200);
        assert_eq!(ov.selected_candidate_id.as_deref(), Some("lrclib:1"));
        assert_eq!(reloaded.load_cached(&key).unwrap().len(), 1);

        reloaded.clear_cache().unwrap();
        assert!(reloaded.load_cached(&key).is_none());
    }
}
