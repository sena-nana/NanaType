mod local;
mod lrclib;
mod netease;
mod qqmusic;

use std::path::Path;
use std::time::Duration;

use nanatype_settings::LyricsProvider;

use crate::model::{LyricCandidate, TrackMeta, normalize_query_text};

pub use local::load_manual_file;

pub fn build_http_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(4)))
        .timeout_global(Some(Duration::from_secs(7)))
        .user_agent(concat!("NanaType/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

pub fn search_local(local_dir: Option<&Path>, track: &TrackMeta) -> Vec<LyricCandidate> {
    local_dir
        .map(|dir| local::search_local_dir(dir, track))
        .unwrap_or_default()
}

pub fn fetch_online(
    agent: &ureq::Agent,
    track: &TrackMeta,
    providers: &[LyricsProvider],
) -> (Vec<LyricCandidate>, Option<String>) {
    let mut all = Vec::new();
    let mut last_error = None;

    for (order_idx, provider) in providers.iter().enumerate() {
        let res = match provider {
            LyricsProvider::Lrclib => lrclib::search(agent, track),
            LyricsProvider::Netease => netease::search(agent, track),
            LyricsProvider::QqMusic => qqmusic::search(agent, track),
        };
        match res {
            Ok(items) => {
                for item in items {
                    if !all
                        .iter()
                        .any(|existing: &LyricCandidate| existing.id == item.id)
                    {
                        all.push(item);
                    }
                }
            }
            Err(err) => {
                nanatype_diag::report!(
                    crate::diag::FETCH_FAILED,
                    provider = order_idx as u64;
                    "{err}"
                );
                last_error = Some(err);
            }
        }
    }

    sort_candidates(&mut all, track, providers);
    (all, last_error)
}

pub fn sort_candidates(
    candidates: &mut [LyricCandidate],
    track: &TrackMeta,
    providers: &[LyricsProvider],
) {
    let want_title = normalize_query_text(&track.title).to_lowercase();
    let want_artist = normalize_query_text(&track.artist).to_lowercase();
    candidates.sort_by(|a, b| {
        let sb = score_candidate(b, &want_title, &want_artist, track.duration_ms, providers);
        let sa = score_candidate(a, &want_title, &want_artist, track.duration_ms, providers);
        sb.cmp(&sa)
    });
}

fn score_candidate(
    c: &LyricCandidate,
    want_title: &str,
    want_artist: &str,
    want_dur_ms: Option<u64>,
    providers: &[LyricsProvider],
) -> i32 {
    let mut score = 0i32;
    if c.has_synced {
        score += 1_000;
    }
    if c.has_word_sync {
        score += 200;
    }
    if c.has_translation {
        score += 50;
    }
    let got_title = normalize_query_text(&c.title).to_lowercase();
    if !want_title.is_empty() && got_title == want_title {
        score += 400;
    } else if !want_title.is_empty()
        && (got_title.contains(want_title) || want_title.contains(&got_title))
    {
        score += 150;
    }
    let got_artist = normalize_query_text(&c.artist).to_lowercase();
    if !want_artist.is_empty() && got_artist == want_artist {
        score += 250;
    } else if !want_artist.is_empty()
        && (got_artist.contains(want_artist) || want_artist.contains(&got_artist))
    {
        score += 100;
    }
    if let (Some(wd), Some(gd)) = (want_dur_ms, c.duration_ms) {
        let diff = wd.abs_diff(gd);
        if diff <= 2_000 {
            score += 200;
        } else if diff <= 5_000 {
            score += 80;
        } else if diff > 15_000 {
            score -= 200;
        }
    }
    let source_bonus = match c.source {
        crate::model::LyricSource::ManualFile => 10_000,
        crate::model::LyricSource::LocalFolder => 5_000,
        crate::model::LyricSource::Lrclib => provider_bonus(LyricsProvider::Lrclib, providers),
        crate::model::LyricSource::Netease => provider_bonus(LyricsProvider::Netease, providers),
        crate::model::LyricSource::QqMusic => provider_bonus(LyricsProvider::QqMusic, providers),
    };
    score + source_bonus
}

fn provider_bonus(p: LyricsProvider, order: &[LyricsProvider]) -> i32 {
    order
        .iter()
        .position(|x| *x == p)
        .map_or(0, |idx| (10usize.saturating_sub(idx) * 15) as i32)
}
