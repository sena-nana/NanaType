use serde::Deserialize;
use url::Url;

use crate::model::{LyricCandidate, LyricSource, TrackMeta, normalize_query_text};
use crate::parser::{merge_tracks, parse_lyrics};

const MAX_BODY_BYTES: u64 = 1024 * 1024;

#[derive(Debug, Deserialize)]
struct QqSearchResp {
    #[serde(default)]
    data: Option<QqSearchData>,
}

#[derive(Debug, Deserialize)]
struct QqSearchData {
    #[serde(default)]
    song: Option<QqSongList>,
}

#[derive(Debug, Deserialize)]
struct QqSongList {
    #[serde(default)]
    list: Vec<QqSong>,
}

#[derive(Debug, Deserialize)]
struct QqSong {
    #[serde(default)]
    songmid: String,
    #[serde(default)]
    songname: String,
    #[serde(default)]
    albumname: String,
    #[serde(default)]
    albummid: String,
    #[serde(default)]
    interval: Option<u64>,
    #[serde(default)]
    singer: Vec<QqSinger>,
}

#[derive(Debug, Deserialize)]
struct QqSinger {
    #[serde(default)]
    name: String,
}

#[derive(Debug, Deserialize)]
struct QqLyricResp {
    #[serde(default)]
    lyric: Option<String>,
    #[serde(default)]
    trans: Option<String>,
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

    let mut url = Url::parse("https://c.y.qq.com/soso/fcgi-bin/client_search_cp")
        .map_err(|e| e.to_string())?;
    {
        let mut pairs = url.query_pairs_mut();
        pairs.append_pair("format", "json");
        pairs.append_pair("p", "1");
        pairs.append_pair("n", "5");
        pairs.append_pair("w", &query);
    }

    let mut resp = agent
        .get(url.as_str())
        .header("Referer", "https://y.qq.com/")
        .call()
        .map_err(|e| e.to_string())?;
    let bytes = resp
        .body_mut()
        .with_config()
        .limit(MAX_BODY_BYTES)
        .read_to_vec()
        .map_err(|e| e.to_string())?;
    let parsed: QqSearchResp = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    let list = parsed
        .data
        .and_then(|d| d.song)
        .map(|s| s.list)
        .unwrap_or_default();

    let mut out = Vec::new();
    for song in list.into_iter().take(4) {
        if song.songmid.is_empty() {
            continue;
        }
        if let Ok(Some(cand)) = fetch_song_lyric(agent, &song) {
            out.push(cand);
        }
    }
    Ok(out)
}

fn fetch_song_lyric(agent: &ureq::Agent, song: &QqSong) -> Result<Option<LyricCandidate>, String> {
    let mut url = Url::parse("https://c.y.qq.com/lyric/fcgi-bin/fcg_query_lyric_new.fcg")
        .map_err(|e| e.to_string())?;
    {
        let mut pairs = url.query_pairs_mut();
        pairs.append_pair("songmid", &song.songmid);
        pairs.append_pair("format", "json");
        pairs.append_pair("nobase64", "1");
        pairs.append_pair("g_tk", "5381");
    }

    let mut resp = agent
        .get(url.as_str())
        .header("Referer", "https://y.qq.com/")
        .call()
        .map_err(|e| e.to_string())?;
    let bytes = resp
        .body_mut()
        .with_config()
        .limit(MAX_BODY_BYTES)
        .read_to_vec()
        .map_err(|e| e.to_string())?;
    let lr: QqLyricResp = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    let Some(raw) = lr.lyric.filter(|s| !s.trim().is_empty()) else {
        return Ok(None);
    };
    let clean_raw = unescape_html(&raw);
    let mut parsed = parse_lyrics(&clean_raw);
    if parsed.lines.is_empty() {
        return Ok(None);
    }
    let trans = lr.trans.map(|t| unescape_html(&t));
    merge_tracks(&mut parsed, trans.as_deref(), None);

    let artist = song
        .singer
        .iter()
        .map(|s| s.name.trim())
        .filter(|n| !n.is_empty())
        .collect::<Vec<_>>()
        .join(" / ");
    let has_synced = !parsed.plain_only;

    let cover_url = (!song.albummid.trim().is_empty()).then(|| {
        format!(
            "https://y.gtimg.cn/music/photo_new/T002R300x300M000{}.jpg",
            song.albummid.trim()
        )
    });

    Ok(Some(LyricCandidate {
        id: format!("qq:{}", song.songmid),
        source: LyricSource::QqMusic,
        title: song.songname.clone(),
        artist,
        album: song.albumname.clone(),
        duration_ms: song.interval.filter(|&s| s > 0).map(|s| s * 1_000),
        has_synced,
        has_word_sync: parsed.has_word_sync,
        has_translation: parsed.has_translation,
        has_romaji: parsed.has_romaji,
        cover_url,
        lyrics: parsed,
    }))
}

fn unescape_html(input: &str) -> String {
    input
        .replace("&apos;", "'")
        .replace("&#39;", "'")
        .replace("&quot;", "\"")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
}
