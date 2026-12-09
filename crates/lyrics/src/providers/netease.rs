use serde::Deserialize;
use url::Url;

use crate::model::{LyricCandidate, LyricSource, TrackMeta, normalize_query_text};
use crate::parser::{merge_tracks, parse_lyrics};

const MAX_BODY_BYTES: u64 = 1024 * 1024;

#[derive(Debug, Deserialize)]
struct SearchResp {
    #[serde(default)]
    result: Option<SearchResult>,
}

#[derive(Debug, Deserialize)]
struct SearchResult {
    #[serde(default)]
    songs: Vec<NeteaseSong>,
}

#[derive(Debug, Deserialize)]
struct NeteaseSong {
    id: u64,
    #[serde(default)]
    name: String,
    #[serde(default)]
    duration: Option<u64>,
    #[serde(default)]
    artists: Vec<NeteaseArtist>,
    #[serde(default)]
    album: Option<NeteaseAlbum>,
}

#[derive(Debug, Deserialize)]
struct NeteaseArtist {
    #[serde(default)]
    name: String,
}

#[derive(Debug, Deserialize)]
struct NeteaseAlbum {
    #[serde(default)]
    name: String,
    #[serde(default, rename = "picUrl")]
    pic_url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct LyricResp {
    #[serde(default)]
    lrc: Option<LyricText>,
    #[serde(default)]
    tlyric: Option<LyricText>,
    #[serde(default)]
    romalrc: Option<LyricText>,
    #[serde(default)]
    yrc: Option<LyricText>,
}

#[derive(Debug, Deserialize)]
struct LyricText {
    #[serde(default)]
    lyric: String,
}

pub fn search(agent: &ureq::Agent, track: &TrackMeta) -> Result<Vec<LyricCandidate>, String> {
    let title = normalize_query_text(&track.title);
    let artist = normalize_query_text(&track.artist);
    if title.is_empty() {
        return Ok(Vec::new());
    }
    let query = if artist.is_empty() {
        title
    } else {
        format!("{title} {artist}")
    };

    let mut search_url =
        Url::parse("https://music.163.com/api/search/get/web").map_err(|e| e.to_string())?;
    {
        let mut pairs = search_url.query_pairs_mut();
        pairs.append_pair("csrf_token", "");
        pairs.append_pair("type", "1");
        pairs.append_pair("limit", "5");
        pairs.append_pair("offset", "0");
        pairs.append_pair("s", &query);
    }

    let mut resp = agent
        .get(search_url.as_str())
        .header("Referer", "https://music.163.com/")
        .call()
        .map_err(|e| e.to_string())?;
    let bytes = resp
        .body_mut()
        .with_config()
        .limit(MAX_BODY_BYTES)
        .read_to_vec()
        .map_err(|e| e.to_string())?;
    let parsed_search: SearchResp = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    let songs = parsed_search.result.map(|r| r.songs).unwrap_or_default();

    let mut out = Vec::new();
    for song in songs.into_iter().take(4) {
        if let Ok(Some(cand)) = fetch_song_lyric(agent, &song) {
            out.push(cand);
        }
    }
    Ok(out)
}

fn fetch_song_lyric(
    agent: &ureq::Agent,
    song: &NeteaseSong,
) -> Result<Option<LyricCandidate>, String> {
    let url = format!(
        "https://music.163.com/api/song/lyric?id={}&lv=-1&kv=-1&tv=-1&rv=-1&yv=-1",
        song.id
    );
    let mut resp = agent
        .get(&url)
        .header("Referer", "https://music.163.com/")
        .call()
        .map_err(|e| e.to_string())?;
    let bytes = resp
        .body_mut()
        .with_config()
        .limit(MAX_BODY_BYTES)
        .read_to_vec()
        .map_err(|e| e.to_string())?;
    let lr: LyricResp = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;

    let yrc_raw = lr.yrc.map(|y| y.lyric).filter(|s| !s.trim().is_empty());
    let lrc_raw = lr.lrc.map(|l| l.lyric).filter(|s| !s.trim().is_empty());
    let parsed = yrc_raw
        .as_deref()
        .map(parse_lyrics)
        .filter(|p| !p.lines.is_empty())
        .or_else(|| {
            lrc_raw
                .as_deref()
                .map(parse_lyrics)
                .filter(|p| !p.lines.is_empty())
        });
    let Some(mut parsed) = parsed else {
        return Ok(None);
    };
    let tlyric = lr.tlyric.map(|t| t.lyric);
    let romalrc = lr.romalrc.map(|r| r.lyric);
    merge_tracks(&mut parsed, tlyric.as_deref(), romalrc.as_deref());

    let artist = song
        .artists
        .iter()
        .map(|a| a.name.trim())
        .filter(|n| !n.is_empty())
        .collect::<Vec<_>>()
        .join(" / ");
    let album = song
        .album
        .as_ref()
        .map(|a| a.name.clone())
        .unwrap_or_default();
    let cover_url = song
        .album
        .as_ref()
        .and_then(|a| a.pic_url.as_deref())
        .map(str::trim)
        .filter(|u| !u.is_empty())
        .map(|u| {
            if let Some(rest) = u.strip_prefix("http://") {
                format!("https://{rest}")
            } else {
                u.to_owned()
            }
        });
    let has_synced = !parsed.plain_only;

    Ok(Some(LyricCandidate {
        id: format!("netease:{}", song.id),
        source: LyricSource::Netease,
        title: song.name.clone(),
        artist,
        album,
        duration_ms: song.duration.filter(|&d| d > 0),
        has_synced,
        has_word_sync: parsed.has_word_sync,
        has_translation: parsed.has_translation,
        has_romaji: parsed.has_romaji,
        cover_url,
        lyrics: parsed,
    }))
}
