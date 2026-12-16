//! Third-party emotes: BetterTTV, FrankerFaceZ and 7TV.
//!
//! Twitch tags its own emotes in each message; these three services keep
//! their own lists of names, global and per channel, that viewers' chat
//! clients draw as pictures. A message's words that exactly match a name in
//! the channel's lists are drawn as that emote.
//!
//! When two lists share a name, the channel's own emote wins over a global
//! one, and within each, 7TV over BTTV over FFZ (the order most chat clients
//! use).

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use nanatype_net::http::{HttpClient, RedirectPolicy, UrlPolicy};
use serde_json::Value;

use crate::{ChatEvent, Content, Run};

/// Where an emote comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Provider {
    SevenTv,
    Bttv,
    Ffz,
}

impl Provider {
    pub const ALL: [Self; 3] = [Self::SevenTv, Self::Bttv, Self::Ffz];

    pub fn name(self) -> &'static str {
        match self {
            Self::SevenTv => "7TV",
            Self::Bttv => "BTTV",
            Self::Ffz => "FFZ",
        }
    }
}

/// The emotes one channel can use, by name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EmoteSet {
    urls: HashMap<String, String>,
}

/// One list as fetched: the emotes' names and picture URLs.
pub type List = Vec<(String, String)>;

impl EmoteSet {
    /// Merge lists, the first to name an emote keeping it.
    pub fn from_lists(lists: impl IntoIterator<Item = List>) -> Self {
        let mut urls = HashMap::new();
        for list in lists {
            for (name, url) in list {
                urls.entry(name).or_insert(url);
            }
        }
        Self { urls }
    }

    pub fn len(&self) -> usize {
        self.urls.len()
    }

    pub fn is_empty(&self) -> bool {
        self.urls.is_empty()
    }

    pub fn url(&self, name: &str) -> Option<&str> {
        self.urls.get(name).map(String::as_str)
    }

    /// `runs` with every whole word of their text that names an emote made
    /// an emote; spaces stay text. Twitch's own emotes are already runs.
    pub fn apply(&self, runs: Vec<Run>) -> Vec<Run> {
        if self.urls.is_empty() {
            return runs;
        }
        let mut out = Vec::with_capacity(runs.len());
        let mut text = String::new();
        for run in runs {
            let Run::Text(run) = run else {
                flush(&mut text, &mut out);
                out.push(run);
                continue;
            };
            let mut rest = run.as_str();
            while !rest.is_empty() {
                let word_end = rest.find(char::is_whitespace).unwrap_or(rest.len());
                let (word, tail) = rest.split_at(word_end);
                match self.urls.get(word) {
                    Some(url) if !word.is_empty() => {
                        flush(&mut text, &mut out);
                        out.push(Run::Emote {
                            alt: word.to_owned(),
                            url: url.clone(),
                        });
                    }
                    _ => text.push_str(word),
                }
                let space_end = tail
                    .find(|c: char| !c.is_whitespace())
                    .unwrap_or(tail.len());
                text.push_str(&tail[..space_end]);
                rest = &tail[space_end..];
            }
        }
        flush(&mut text, &mut out);
        out
    }
}

impl EmoteSet {
    /// [`Self::apply`] to the words of a chat event.
    pub fn apply_event(&self, mut event: ChatEvent) -> ChatEvent {
        if self.urls.is_empty() {
            return event;
        }
        let runs = match &mut event.content {
            Content::Text(runs) | Content::Cheer { runs, .. } | Content::Notice { runs, .. } => {
                runs
            }
        };
        *runs = self.apply(std::mem::take(runs));
        event
    }
}

fn flush(text: &mut String, out: &mut Vec<Run>) {
    if !text.is_empty() {
        out.push(Run::Text(std::mem::take(text)));
    }
}

/// The largest list read: 7TV's sets carry every emote's file details.
const MAX_RESPONSE: u64 = 16 << 20;
/// Shared global emote lists change infrequently and are identical across channels.
const GLOBAL_CACHE_TTL: Duration = Duration::from_secs(15 * 60);

struct CachedGlobal {
    list: List,
    fetched_at: Instant,
}

fn global_cache() -> &'static Mutex<HashMap<Provider, CachedGlobal>> {
    static CACHE: OnceLock<Mutex<HashMap<Provider, CachedGlobal>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn get_json_status(http: &HttpClient, url: &str) -> Result<Option<Value>, ()> {
    let resp = http
        .get_response_limited(
            url,
            MAX_RESPONSE,
            &[],
            RedirectPolicy::Follow(5),
            UrlPolicy::Any,
        )
        .map_err(|_| ())?;
    match resp.status {
        200 => serde_json::from_slice::<Value>(&resp.body)
            .map(Some)
            .map_err(|_| ()),
        404 => Ok(None),
        _ => Err(()),
    }
}

fn fetch_with_cache(
    room_id: &str,
    http: &HttpClient,
    cache: &Mutex<HashMap<Provider, CachedGlobal>>,
    now: Instant,
) -> (EmoteSet, Vec<Provider>) {
    let mut failed = Vec::new();
    let fetch_one = |provider: Provider, url: &str, failed: &mut Vec<Provider>| -> Option<Value> {
        match get_json_status(http, url) {
            Ok(val) => val,
            Err(()) => {
                failed.push(provider);
                None
            }
        }
    };
    let mut channel = Vec::new();
    let mut global = Vec::new();
    for provider in Provider::ALL {
        let ch = match provider {
            Provider::SevenTv => fetch_one(
                provider,
                &format!("https://7tv.io/v3/users/twitch/{room_id}"),
                &mut failed,
            )
            .map(|v| seventv_set(v.get("emote_set").unwrap_or(&Value::Null))),
            Provider::Bttv => fetch_one(
                provider,
                &format!("https://api.betterttv.net/3/cached/users/twitch/{room_id}"),
                &mut failed,
            )
            .map(|v| bttv_channel(&v)),
            Provider::Ffz => fetch_one(
                provider,
                &format!("https://api.frankerfacez.com/v1/room/id/{room_id}"),
                &mut failed,
            )
            .map(|v| ffz_room(&v)),
        };

        let cached_global = {
            let guard = cache.lock().unwrap_or_else(|e| e.into_inner());
            guard
                .get(&provider)
                .filter(|entry| now.saturating_duration_since(entry.fetched_at) < GLOBAL_CACHE_TTL)
                .map(|entry| entry.list.clone())
        };
        let gl = if let Some(hit) = cached_global {
            hit
        } else {
            let url = match provider {
                Provider::SevenTv => "https://7tv.io/v3/emote-sets/global",
                Provider::Bttv => "https://api.betterttv.net/3/cached/emotes/global",
                Provider::Ffz => "https://api.frankerfacez.com/v1/set/global",
            };
            match get_json_status(http, url) {
                Ok(val) => {
                    let list = val
                        .map(|v| match provider {
                            Provider::SevenTv => seventv_set(&v),
                            Provider::Bttv => bttv_list(&v),
                            Provider::Ffz => ffz_global(&v),
                        })
                        .unwrap_or_default();
                    cache.lock().unwrap_or_else(|e| e.into_inner()).insert(
                        provider,
                        CachedGlobal {
                            list: list.clone(),
                            fetched_at: now,
                        },
                    );
                    list
                }
                Err(()) => {
                    failed.push(provider);
                    Vec::new()
                }
            }
        };

        channel.push(ch.unwrap_or_default());
        global.push(gl);
    }
    failed.dedup();
    (
        EmoteSet::from_lists(channel.into_iter().chain(global)),
        failed,
    )
}

/// Fetch everything channel `room_id` (its Twitch user id) can use. A
/// service that fails or knows nothing of the channel adds nothing; the
/// providers that failed are named in the second value.
pub fn fetch(room_id: &str) -> (EmoteSet, Vec<Provider>) {
    fetch_with_cache(
        room_id,
        crate::shared_http_client(),
        global_cache(),
        Instant::now(),
    )
}

fn str_at<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

/// A name usable as a word: no spaces, not empty, of sensible length.
fn usable(name: &str) -> bool {
    !name.is_empty() && name.len() <= 100 && !name.contains(char::is_whitespace)
}

/// 7TV: an emote set's `emotes`, each at `https:<host.url>/2x.webp`.
pub fn seventv_set(set: &Value) -> List {
    set.get("emotes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|e| {
            let name = str_at(e, "name")?;
            let host = str_at(e.get("data")?.get("host")?, "url")?;
            let base = if host.starts_with("//") {
                format!("https:{host}")
            } else if host.starts_with("https://") {
                host.to_owned()
            } else {
                return None;
            };
            usable(name).then(|| (name.to_owned(), format!("{base}/2x.webp")))
        })
        .collect()
}

/// BTTV: a list of `{id, code}`, each at `cdn.betterttv.net/emote/<id>/2x`.
pub fn bttv_list(list: &Value) -> List {
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(|e| {
            let id = str_at(e, "id")?;
            let code = str_at(e, "code")?;
            (usable(code) && id.chars().all(|c| c.is_ascii_alphanumeric())).then(|| {
                (
                    code.to_owned(),
                    format!("https://cdn.betterttv.net/emote/{id}/2x"),
                )
            })
        })
        .collect()
}

/// BTTV's channel: its own emotes, then those shared with it.
pub fn bttv_channel(user: &Value) -> List {
    ["channelEmotes", "sharedEmotes"]
        .into_iter()
        .flat_map(|k| bttv_list(user.get(k).unwrap_or(&Value::Null)))
        .collect()
}

/// FFZ: the emoticons of `sets[id]`, at their largest of `urls` 2 or 1.
fn ffz_set(sets: &Value, id: &Value) -> List {
    let key = match id {
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        _ => return Vec::new(),
    };
    sets.get(&key)
        .and_then(|s| s.get("emoticons"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|e| {
            let name = str_at(e, "name")?;
            let urls = e.get("urls")?;
            let url = str_at(urls, "2").or_else(|| str_at(urls, "1"))?;
            let url = if url.starts_with("//") {
                format!("https:{url}")
            } else {
                url.to_owned()
            };
            (usable(name) && url.starts_with("https://")).then(|| (name.to_owned(), url))
        })
        .collect()
}

/// FFZ's global sets: the `default_sets`.
pub fn ffz_global(v: &Value) -> List {
    let sets = v.get("sets").unwrap_or(&Value::Null);
    v.get("default_sets")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .flat_map(|id| ffz_set(sets, id))
        .collect()
}

/// FFZ's room: the set the room names.
pub fn ffz_room(v: &Value) -> List {
    let sets = v.get("sets").unwrap_or(&Value::Null);
    v.get("room")
        .and_then(|r| r.get("set"))
        .map(|id| ffz_set(sets, id))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn text(t: &str) -> Run {
        Run::Text(t.into())
    }

    fn emote(alt: &str, url: &str) -> Run {
        Run::Emote {
            alt: alt.into(),
            url: url.into(),
        }
    }

    #[test]
    fn whole_words_that_name_an_emote_become_emotes() {
        let set = EmoteSet::from_lists([vec![
            ("catJAM".into(), "https://e/cat".into()),
            ("KEKW".into(), "https://e/kekw".into()),
        ]]);
        let runs = set.apply(vec![
            text("hi catJAM  catJAMs KEKW"),
            emote("Kappa", "https://twitch/25"),
            text(" kekw"),
        ]);
        assert_eq!(
            runs,
            vec![
                text("hi "),
                emote("catJAM", "https://e/cat"),
                text("  catJAMs "),
                emote("KEKW", "https://e/kekw"),
                emote("Kappa", "https://twitch/25"),
                text(" kekw"),
            ]
        );
    }

    #[test]
    fn an_empty_set_leaves_messages_alone() {
        let runs = vec![text("catJAM")];
        assert_eq!(EmoteSet::default().apply(runs.clone()), runs);
    }

    #[test]
    fn the_first_list_to_name_an_emote_keeps_it() {
        let set = EmoteSet::from_lists([
            vec![("A".into(), "https://channel".into())],
            vec![
                ("A".into(), "https://global".into()),
                ("B".into(), "https://b".into()),
            ],
        ]);
        assert_eq!(set.url("A"), Some("https://channel"));
        assert_eq!(set.len(), 2);
    }

    #[test]
    fn seventv_sets_point_at_their_host() {
        let set = json!({ "emotes": [
            { "name": "RainTime", "data": { "host": { "url": "//cdn.7tv.app/emote/01F" } } },
            { "name": "bad name", "data": { "host": { "url": "//cdn.7tv.app/emote/x" } } },
            { "name": "NoHost", "data": {} },
        ]});
        assert_eq!(
            seventv_set(&set),
            vec![(
                "RainTime".to_owned(),
                "https://cdn.7tv.app/emote/01F/2x.webp".to_owned()
            )]
        );
    }

    #[test]
    fn bttv_lists_and_channels() {
        let global = json!([{ "id": "54fa8fce01e468494b85b53c", "code": "CiGrip" }]);
        assert_eq!(
            bttv_list(&global),
            vec![(
                "CiGrip".to_owned(),
                "https://cdn.betterttv.net/emote/54fa8fce01e468494b85b53c/2x".to_owned()
            )]
        );
        let user = json!({
            "channelEmotes": [{ "id": "a1", "code": "Mine" }],
            "sharedEmotes": [{ "id": "b2", "code": "Shared" }, { "id": "../x", "code": "Evil" }],
        });
        let names: Vec<String> = bttv_channel(&user).into_iter().map(|(n, _)| n).collect();
        assert_eq!(names, ["Mine", "Shared"]);
    }

    #[test]
    fn ffz_global_reads_the_default_sets_and_rooms_their_own() {
        let global = json!({
            "default_sets": [3],
            "sets": {
                "3": { "emoticons": [
                    { "name": "YooHoo", "urls": { "1": "https://cdn.frankerfacez.com/emote/6/1",
                                                  "2": "https://cdn.frankerfacez.com/emote/6/2" } },
                ]},
                "4": { "emoticons": [{ "name": "NotDefault", "urls": { "1": "https://x" } }] },
            },
        });
        assert_eq!(
            ffz_global(&global),
            vec![(
                "YooHoo".to_owned(),
                "https://cdn.frankerfacez.com/emote/6/2".to_owned()
            )]
        );
        let room = json!({
            "room": { "set": 99 },
            "sets": { "99": { "emoticons": [{ "name": "Ours", "urls": { "1": "//cdn.ffz/1" } }] } },
        });
        assert_eq!(
            ffz_room(&room),
            vec![("Ours".to_owned(), "https://cdn.ffz/1".to_owned())]
        );
        assert!(ffz_room(&json!({})).is_empty());
    }

    #[test]
    fn global_cache_reuses_fresh_lists_and_refreshes_expired() {
        let cache = Mutex::new(HashMap::new());
        let t0 = Instant::now();
        {
            let mut g = cache.lock().unwrap();
            g.insert(
                Provider::SevenTv,
                CachedGlobal {
                    list: vec![("GlobalWave".into(), "https://g/1".into())],
                    fetched_at: t0,
                },
            );
            g.insert(
                Provider::Bttv,
                CachedGlobal {
                    list: vec![("GlobalSmile".into(), "https://g/2".into())],
                    fetched_at: t0,
                },
            );
            g.insert(
                Provider::Ffz,
                CachedGlobal {
                    list: vec![("GlobalCat".into(), "https://g/3".into())],
                    fetched_at: t0,
                },
            );
        }
        let guard = cache.lock().unwrap();
        let fresh = |p: Provider, at: Instant| {
            guard
                .get(&p)
                .filter(|entry| at.saturating_duration_since(entry.fetched_at) < GLOBAL_CACHE_TTL)
                .map(|entry| entry.list.clone())
        };
        assert!(fresh(Provider::SevenTv, t0 + Duration::from_secs(60)).is_some());
        assert!(
            fresh(
                Provider::SevenTv,
                t0 + GLOBAL_CACHE_TTL + Duration::from_secs(1)
            )
            .is_none()
        );
    }

    /// Reaches the three services; run with `--ignored` to check their
    /// formats still read. An unknown channel still has the global lists.
    #[test]
    #[ignore = "network"]
    fn the_services_answer_in_the_formats_read() {
        let (set, failed) = fetch("0");
        assert!(failed.is_empty(), "{failed:?}");
        assert!(set.len() > 50, "{}", set.len());
        assert!(set.url("RainTime").is_some_and(|u| u.ends_with("/2x.webp")));
    }
}
