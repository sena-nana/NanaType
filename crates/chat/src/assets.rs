//! Publishes chat immediately; a bounded pool fills stable image references later.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use crate::blive::chat::ChatEvent;
use crate::message::{ChatMessage, Platform};
use crate::twitch;
use crate::twitch::emotes::{EmoteSet, Provider};
use crossbeam_channel::{Sender, bounded, unbounded};
use nanatype_model::AssetRef;
use nanatype_net::http::{HttpClient, HttpClientOptions, RedirectPolicy, UrlPolicy};

const AVATAR_TTL: Duration = Duration::from_secs(3 * 24 * 3600);
const RETRY_AFTER: Duration = Duration::from_secs(10 * 60);
const META_RECHECK: Duration = Duration::from_secs(60);
const MAX_META_CACHE: usize = 4096;
const TIMEOUT: Duration = Duration::from_secs(4);
const MAX_BYTES: u64 = 4 * 1024 * 1024;
const AVATAR_PX: u32 = 128;
const EMOTE_PX: u32 = 160;
const WORKERS: usize = 4;
/// Downloaded viewer pictures unused this long are deleted at start.
/// Pasted images share the folder but are history content and never pruned.
const CACHE_MAX_AGE: Duration = Duration::from_secs(30 * 24 * 3600);
const CACHE_MAX_BYTES: u64 = 128 * 1024 * 1024;
const PRUNE_EVERY_WRITES: usize = 64;
const CACHE_PREFIXES: &[&str] = &["blive-", "twitch-"];

fn shared_client() -> &'static HttpClient {
    static CLIENT: LazyLock<HttpClient> = LazyLock::new(|| {
        HttpClient::new(HttpClientOptions {
            timeout_global: Some(TIMEOUT),
            ..Default::default()
        })
    });
    &CLIENT
}

/// Remove stale or over-budget downloaded chat pictures; a later message downloads them again.
fn prune_cache(dir: &Path) {
    prune_cache_with_cap(dir, CACHE_MAX_AGE, CACHE_MAX_BYTES);
}

fn prune_cache_with_cap(dir: &Path, max_age: Duration, max_bytes: u64) {
    let now = SystemTime::now();
    let mut kept: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
    let mut total = 0u64;
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !CACHE_PREFIXES.iter().any(|p| name.starts_with(p)) {
            continue;
        }
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let modified = meta.modified().unwrap_or(now);
        let age = now.duration_since(modified).unwrap_or(Duration::ZERO);
        if age > max_age {
            let _ = std::fs::remove_file(&path);
            continue;
        }
        let len = meta.len();
        total = total.saturating_add(len);
        kept.push((path, len, modified));
    }
    if total > max_bytes {
        kept.sort_by_key(|(_, _, modified)| *modified);
        for (path, len, _) in kept {
            if total <= max_bytes {
                break;
            }
            if std::fs::remove_file(&path).is_ok() {
                total = total.saturating_sub(len);
            }
        }
    }
}

type DeliverBatchFn = Box<dyn Fn(Vec<ChatMessage>) + Send>;
type ReadyAssetFn = Arc<dyn Fn(AssetRef) + Send + Sync>;

struct StartedPool {
    tx: Sender<(u64, String, Incoming)>,
    jobs: Sender<Job>,
    requests: Arc<Mutex<Requests>>,
}

struct LazyConfig {
    blob_dir: PathBuf,
    deliver: Mutex<Option<DeliverBatchFn>>,
    ready: ReadyAssetFn,
}

pub struct ChatAssetPool {
    config: LazyConfig,
    pool: OnceLock<StartedPool>,
    twitch_emotes: TwitchEmotes,
}

/// The third-party emotes (BTTV, FFZ, 7TV) of the Twitch channel being read.
#[derive(Clone, Default)]
struct TwitchEmotes {
    /// The channel id they are for (empty: none wanted), the set once
    /// fetched, and a count that makes a fetch overtaken by another drop its
    /// result.
    state: Arc<Mutex<(String, Arc<EmoteSet>, u64)>>,
}

impl TwitchEmotes {
    fn current(&self) -> Arc<EmoteSet> {
        self.state.lock().unwrap().1.clone()
    }

    fn want(&self, room: Option<&str>) {
        let room = room.unwrap_or_default();
        let generation = {
            let mut state = self.state.lock().unwrap();
            if state.0 == room {
                return;
            }
            state.0 = room.to_owned();
            state.1 = Arc::default();
            state.2 += 1;
            state.2
        };
        if room.is_empty() {
            return;
        }
        let state = self.state.clone();
        let room = room.to_owned();
        let _ = thread::Builder::new()
            .name("nanatype-twitch-emotes".into())
            .spawn(move || {
                let (set, failed) = twitch::emotes::fetch(&room);
                for provider in failed {
                    let code = match provider {
                        Provider::SevenTv => 0u64,
                        Provider::Bttv => 1,
                        Provider::Ffz => 2,
                    };
                    nanatype_diag::event!(crate::diag::TWITCH_EMOTES_FAILED, provider = code);
                }
                let mut state = state.lock().unwrap();
                if state.2 == generation {
                    state.1 = Arc::new(set);
                }
            });
    }
}

enum Incoming {
    /// Events in the shared chat shape, including blivechat's feed.
    Chat(Platform, ChatEvent),
    Twitch(twitch::ChatEvent),
}

/// Name the saved picture of `url`, queueing its download once per message.
fn emote(jobs: &mut Vec<Job>, platform: Platform, url: &str) -> AssetRef {
    let job = Job::emote(platform.cache_prefix(), url);
    let asset = job.asset();
    if !jobs.iter().any(|j| j.name == job.name) {
        jobs.push(job);
    }
    asset
}

#[derive(Clone)]
struct Job {
    name: String,
    url: String,
    px: u32,
    ttl: Option<Duration>,
}

impl Job {
    fn asset(&self) -> AssetRef {
        AssetRef::Blob(self.name.clone())
    }

    fn avatar(platform: &str, uid: &str, url: &str) -> Option<Self> {
        if url.is_empty() {
            return None;
        }
        let name = if uid.is_empty() || !uid.chars().all(|c| c.is_ascii_alphanumeric()) {
            format!("{platform}-face-u{:016x}", fnv(url))
        } else {
            format!("{platform}-face-{uid}")
        };
        Some(Self {
            name,
            url: url.into(),
            px: AVATAR_PX,
            ttl: Some(AVATAR_TTL),
        })
    }

    fn emote(platform: &str, url: &str) -> Self {
        Self {
            name: format!("{platform}-emote-{:016x}", fnv(url)),
            url: url.into(),
            px: EMOTE_PX,
            ttl: None,
        }
    }

    fn profile(uid: &str, url: &str) -> Option<Self> {
        if url.is_empty() {
            return None;
        }
        let uid = uid.strip_prefix("twitch-").unwrap_or(uid);
        Some(Self {
            name: format!("twitch-profile-{uid}-{:016x}", fnv(url)),
            url: url.into(),
            px: AVATAR_PX,
            ttl: None,
        })
    }
}

struct CachedMeta {
    path: PathBuf,
    modified: SystemTime,
    checked_at: Instant,
}

#[derive(Default)]
struct Requests {
    pending: HashSet<String>,
    failed: HashMap<String, Instant>,
    meta: HashMap<String, CachedMeta>,
    writes_since_prune: usize,
}

impl Requests {
    fn record_meta(&mut self, name: String, path: PathBuf, modified: SystemTime) {
        if self.meta.len() >= MAX_META_CACHE {
            self.meta
                .retain(|_, entry| entry.checked_at.elapsed() < META_RECHECK);
            if self.meta.len() >= MAX_META_CACHE {
                self.meta.clear();
            }
        }
        self.meta.insert(
            name,
            CachedMeta {
                path,
                modified,
                checked_at: Instant::now(),
            },
        );
    }

    fn reserve(&mut self, job: &Job, dir: &Path) -> bool {
        if self.pending.contains(&job.name)
            || self
                .failed
                .get(&job.url)
                .is_some_and(|at| at.elapsed() < RETRY_AFTER)
        {
            return false;
        }
        let path = dir.join(format!("{}.png", job.name));
        if let Some(entry) = self.meta.get(&job.name)
            && entry.path == path
            && entry.checked_at.elapsed() < META_RECHECK
            && job.ttl.is_none_or(|ttl| age_of(entry.modified) < ttl)
        {
            return false;
        }
        if let Some(modified) = file_modified(&path)
            && job.ttl.is_none_or(|ttl| age_of(modified) < ttl)
        {
            touch_file(&path);
            self.record_meta(job.name.clone(), path, SystemTime::now());
            return false;
        }
        self.meta.remove(&job.name);
        self.pending.insert(job.name.clone());
        true
    }
}

const INGEST_BATCH_LIMIT: usize = 64;

impl ChatAssetPool {
    pub fn start_batched(
        blob_dir: PathBuf,
        deliver: impl Fn(Vec<ChatMessage>) + Send + 'static,
        ready: impl Fn(AssetRef) + Send + Sync + 'static,
    ) -> Self {
        Self {
            config: LazyConfig {
                blob_dir,
                deliver: Mutex::new(Some(Box::new(deliver))),
                ready: Arc::new(ready),
            },
            pool: OnceLock::new(),
            twitch_emotes: TwitchEmotes::default(),
        }
    }

    fn ensure_started(&self) -> &StartedPool {
        self.pool.get_or_init(|| {
            let blob_dir = self.config.blob_dir.clone();
            let deliver = self
                .config
                .deliver
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take()
                .expect("ChatAssetPool deliver callback");
            let ready = Arc::clone(&self.config.ready);
            let (tx, rx) = unbounded::<(u64, String, Incoming)>();
            let third_party = self.twitch_emotes.clone();
            let (jobs, work) = bounded::<Job>(512);
            let requests = Arc::new(Mutex::new(Requests::default()));
            {
                let dir = blob_dir.clone();
                let _ = thread::Builder::new()
                    .name("nanatype-chat-prune".into())
                    .spawn(move || prune_cache(&dir));
            }
            for n in 0..WORKERS {
                let work = work.clone();
                let dir = blob_dir.clone();
                let requests = requests.clone();
                let ready = ready.clone();
                thread::Builder::new()
                    .name(format!("nanatype-chat-image-{n}"))
                    .spawn(move || {
                        let http = shared_client();
                        for job in work {
                            let path = dir.join(format!("{}.png", job.name));
                            let result = download_image(http, &job.url, &path, job.px);
                            let should_prune = {
                                let mut state = requests.lock().unwrap();
                                state.pending.remove(&job.name);
                                match &result {
                                    Ok(()) => {
                                        state.record_meta(
                                            job.name.clone(),
                                            path,
                                            SystemTime::now(),
                                        );
                                        state.writes_since_prune += 1;
                                        if state.writes_since_prune >= PRUNE_EVERY_WRITES {
                                            state.writes_since_prune = 0;
                                            true
                                        } else {
                                            false
                                        }
                                    }
                                    Err(_) => {
                                        state.failed.retain(|_, at| at.elapsed() < RETRY_AFTER);
                                        state.failed.insert(job.url.clone(), Instant::now());
                                        false
                                    }
                                }
                            };
                            if should_prune {
                                prune_cache(&dir);
                            }
                            match result {
                                Ok(()) => ready(job.asset()),
                                Err(_) => nanatype_diag::event!(crate::diag::CHAT_PICTURE_FAILED),
                            }
                        }
                    })
                    .expect("spawn chat image worker");
            }
            {
                let jobs = jobs.clone();
                let requests = requests.clone();
                let blob_dir = blob_dir.clone();
                thread::Builder::new()
                    .name("nanatype-chat-ingest".into())
                    .spawn(move || {
                        let mut next = 1u64;
                        while let Ok(first) = rx.recv() {
                            let mut raw = Vec::with_capacity(1);
                            raw.push(first);
                            while raw.len() < INGEST_BATCH_LIMIT {
                                match rx.try_recv() {
                                    Ok(ev) => raw.push(ev),
                                    Err(_) => break,
                                }
                            }
                            let mut batch = Vec::with_capacity(raw.len());
                            let mut pending_jobs = Vec::new();
                            for (epoch, room, event) in raw {
                                // Live platforms add their pictures while the message is built.
                                let (avatar, mut emotes) = match &event {
                                    Incoming::Twitch(_) => (None, vec![]),
                                    Incoming::Chat(platform, event) => {
                                        let prefix = platform.cache_prefix();
                                        match event {
                                            ChatEvent::Text {
                                                author, emoticon, ..
                                            } => (
                                                Job::avatar(
                                                    prefix,
                                                    &author.uid,
                                                    &author.avatar_url,
                                                ),
                                                emoticon
                                                    .as_deref()
                                                    .map(|url| Job::emote(prefix, url))
                                                    .into_iter()
                                                    .collect(),
                                            ),
                                            ChatEvent::Gift { author, .. }
                                            | ChatEvent::Member { author, .. }
                                            | ChatEvent::SuperChat { author, .. } => (
                                                Job::avatar(
                                                    prefix,
                                                    &author.uid,
                                                    &author.avatar_url,
                                                ),
                                                vec![],
                                            ),
                                            _ => continue,
                                        }
                                    }
                                };
                                let message = match event {
                                    Incoming::Chat(platform, event) => ChatMessage::from_event(
                                        event,
                                        avatar.as_ref().map(Job::asset),
                                        emotes.first().map(Job::asset),
                                        next,
                                    )
                                    .map(|m| ChatMessage { platform, ..m }),
                                    Incoming::Twitch(event) => Some(ChatMessage::from_twitch(
                                        third_party.current().apply_event(event),
                                        &mut |url| emote(&mut emotes, Platform::Twitch, url),
                                        next,
                                    )),
                                };
                                if let Some(mut message) = message {
                                    message.epoch = epoch;
                                    message.room = room;
                                    next += 1;
                                    batch.push(message);
                                }
                                pending_jobs.extend(avatar.into_iter().chain(emotes));
                            }
                            if !batch.is_empty() {
                                // Deliver before scheduling any network work, preserving arrival order.
                                deliver(batch);
                            }
                            for job in pending_jobs {
                                let mut state = requests.lock().unwrap();
                                if state.reserve(&job, &blob_dir)
                                    && jobs.try_send(job.clone()).is_err()
                                {
                                    state.pending.remove(&job.name);
                                }
                            }
                        }
                    })
                    .expect("spawn chat ingest");
            }
            StartedPool { tx, jobs, requests }
        })
    }

    /// Cache an account's profile avatar on the unified worker pool.
    pub fn profile_avatar(&self, uid: &str, url: &str) -> Option<AssetRef> {
        let job = Job::profile(uid, url)?;
        let asset = job.asset();
        let pool = self.ensure_started();
        let mut state = pool.requests.lock().unwrap();
        if state.reserve(&job, &self.config.blob_dir) && pool.jobs.try_send(job.clone()).is_err() {
            state.pending.remove(&job.name);
        }
        Some(asset)
    }

    /// Draw the third-party emotes of Twitch channel `room` (its user id) in
    /// its chat from now on, fetching them once; `None` drops them.
    pub fn twitch_emotes(&self, room: Option<&str>) {
        if room.is_some() {
            let _ = self.ensure_started();
        }
        self.twitch_emotes.want(room);
    }

    /// blivechat-shaped chat (blivechat, 彗星号, LAPLACE) has no room of its
    /// own: a 彗星号 feed can mix rooms.
    pub fn blive(&self, platform: Platform, epoch: u64, event: ChatEvent) {
        let _ =
            self.ensure_started()
                .tx
                .send((epoch, String::new(), Incoming::Chat(platform, event)));
    }

    pub fn twitch(&self, epoch: u64, channel: String, event: twitch::ChatEvent) {
        let _ = self
            .ensure_started()
            .tx
            .send((epoch, channel, Incoming::Twitch(event)));
    }
}

fn decode_image(bytes: &[u8]) -> Result<image::DynamicImage, String> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    reader.limits(nanatype_platform::media::image_limits(
        4096,
        64 * 1024 * 1024,
    ));
    reader.decode().map_err(|e| e.to_string())
}

fn download_image(http: &HttpClient, url: &str, path: &Path, px: u32) -> Result<(), String> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("unsupported image URL".into());
    }
    let bytes = http
        .get_bytes_limited(
            url,
            MAX_BYTES,
            &[],
            RedirectPolicy::Follow(5),
            UrlPolicy::Any,
        )
        .map_err(|e| e.to_string())?;
    let image = decode_image(&bytes)?;
    // Written atomically via sibling `.part` + `sync_all` + rename, so a reader never sees half a file.
    if image.width() <= px
        && image.height() <= px
        && image::guess_format(&bytes).ok() == Some(image::ImageFormat::Png)
    {
        nanatype_platform::fs::write_atomic_to(path, &bytes).map_err(|e| e.to_string())
    } else {
        let image = if image.width() > px || image.height() > px {
            image.thumbnail(px, px)
        } else {
            image
        };
        let mut png = Vec::new();
        image
            .into_rgba8()
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .map_err(|e| e.to_string())?;
        nanatype_platform::fs::write_atomic_to(path, &png).map_err(|e| e.to_string())
    }
}

fn touch_file(path: &Path) {
    if let Ok(file) = std::fs::File::options().write(true).open(path) {
        let _ = file.set_modified(SystemTime::now());
    }
}

fn file_modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).ok()?.modified().ok()
}

fn age_of(modified: SystemTime) -> Duration {
    SystemTime::now()
        .duration_since(modified)
        .unwrap_or(Duration::ZERO)
}

fn fnv(text: &str) -> u64 {
    nanatype_model::codec::fnv1a64(text.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blive::chat::Author;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    fn event(url: String, n: u64) -> ChatEvent {
        ChatEvent::Text {
            id: n.to_string(),
            author: Author {
                uid: "42".into(),
                name: "观众".into(),
                avatar_url: url,
                ..Default::default()
            },
            content: format!("message {n}"),
            emoticon: None,
            at_ms: n,
        }
    }

    fn scratch(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "nanatype-chat-{label}-{}-{}",
            std::process::id(),
            nanatype_model::unix_millis()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn slow_images_do_not_hold_messages_and_duplicate_requests_coalesce() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/face", listener.local_addr().unwrap());
        let (accepted_tx, accepted) = bounded(1);
        let (release, gate) = bounded(1);
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.read(&mut [0; 2048]);
            accepted_tx.send(()).unwrap();
            gate.recv_timeout(Duration::from_secs(3)).unwrap();
            stream
                .write_all(
                    b"HTTP/1.1 503 Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .unwrap();
            listener.set_nonblocking(true).unwrap();
            thread::sleep(Duration::from_millis(50));
            assert!(listener.accept().is_err(), "duplicate avatar downloads");
        });
        let (messages, got) = unbounded();
        let (ready, assets) = unbounded();
        let service = ChatAssetPool::start_batched(
            scratch("slow"),
            move |batch| {
                for m in batch {
                    let _ = messages.send(m);
                }
            },
            move |a| {
                let _ = ready.send(a);
            },
        );
        service.blive(Platform::Blivechat, 0, event(url.clone(), 1));
        accepted.recv_timeout(Duration::from_secs(2)).unwrap();
        for n in 2..=20 {
            service.blive(Platform::Blivechat, 0, event(url.clone(), n));
        }
        for n in 1..=20 {
            let m = got
                .recv_timeout(Duration::from_millis(300))
                .expect("message must not wait for image");
            assert_eq!(m.seq, n);
            assert_eq!(m.doc.plain_text(), format!("message {n}"));
            assert_eq!(m.user.avatar, Some(AssetRef::Blob("blive-face-42".into())));
        }
        release.send(()).unwrap();
        server.join().unwrap();
        assert!(assets.try_recv().is_err());
    }

    #[test]
    fn successful_images_fill_the_same_reference_without_delivering_another_message() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/face", listener.local_addr().unwrap());
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(8, 8, image::Rgba([200, 20, 50, 255]))
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.read(&mut [0; 2048]);
            let bytes = png.into_inner();
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                bytes.len()
            )
            .unwrap();
            stream.write_all(&bytes).unwrap();
        });
        let dir = scratch("ready");
        let (messages, got) = unbounded();
        let (ready, assets) = unbounded();
        let service = ChatAssetPool::start_batched(
            dir.clone(),
            move |batch| {
                for m in batch {
                    let _ = messages.send(m);
                }
            },
            move |a| {
                let _ = ready.send(a);
            },
        );
        service.blive(Platform::Blivechat, 0, event(url, 1));
        let message = got.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(
            Some(assets.recv_timeout(Duration::from_secs(2)).unwrap()),
            message.user.avatar
        );
        assert!(dir.join("blive-face-42.png").is_file());
        assert!(got.try_recv().is_err());
        server.join().unwrap();
    }

    #[test]
    fn cached_and_recently_failed_images_do_not_use_the_pool() {
        let dir = scratch("cache");
        let job = Job::avatar("blive", "42", "http://example.invalid/face").unwrap();
        let mut state = Requests::default();
        assert!(state.reserve(&job, &dir));
        assert!(!state.reserve(&job, &dir));
        state.pending.clear();
        state.failed.insert(job.url.clone(), Instant::now());
        assert!(!state.reserve(&job, &dir));
        state.failed.insert(
            job.url.clone(),
            Instant::now() - RETRY_AFTER - Duration::from_secs(1),
        );
        assert!(state.reserve(&job, &dir));
        state.pending.clear();
        state.failed.clear();
        std::fs::write(dir.join("blive-face-42.png"), b"cached").unwrap();
        assert!(!state.reserve(&job, &dir));
        // Hot authors hit the in-memory metadata cache without re-statting disk.
        std::fs::remove_file(dir.join("blive-face-42.png")).unwrap();
        assert!(!state.reserve(&job, &dir));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn profile_avatar_uses_bounded_pool_and_caches_file() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/profile", listener.local_addr().unwrap());
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(8, 8, image::Rgba([20, 120, 220, 255]))
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let bytes = png.into_inner();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.read(&mut [0; 2048]);
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                bytes.len()
            )
            .unwrap();
            stream.write_all(&bytes).unwrap();
        });
        let dir = scratch("profile");
        let (tx, rx) = unbounded();
        let service = ChatAssetPool::start_batched(
            dir.clone(),
            |_| {},
            move |a| {
                let _ = tx.send(a);
            },
        );
        let asset = service.profile_avatar("99", &url).unwrap();
        assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), asset);
        let AssetRef::Blob(name) = asset else {
            panic!("expected blob asset");
        };
        assert!(name.starts_with("twitch-profile-99-"), "{name}");
        assert!(!name.contains("twitch-profile-twitch-"), "{name}");
        assert!(dir.join(format!("{name}.png")).is_file());
        server.join().unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn batched_ingest_preserves_arrival_order_and_coalesces_bursts() {
        let dir = scratch("batch");
        let (tx, rx) = unbounded();
        let service = ChatAssetPool::start_batched(
            dir.clone(),
            move |batch| {
                let _ = tx.send(batch);
            },
            |_| {},
        );
        for n in 1..=20 {
            service.blive(Platform::Blivechat, 0, event(String::new(), n));
        }
        let mut received = Vec::new();
        while received.len() < 20 {
            let batch = rx.recv_timeout(Duration::from_secs(2)).unwrap();
            received.extend(batch);
        }
        let seqs: Vec<_> = received.iter().map(|m| m.seq).collect();
        let expected: Vec<_> = (1..=20).collect();
        assert_eq!(seqs, expected);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn prune_cache_enforces_size_cap_oldest_first_and_keeps_pasted_blobs() {
        let dir = scratch("prune-cap");
        let write_aged = |name: &str, size: usize, age_secs: u64| {
            let p = dir.join(name);
            std::fs::write(&p, vec![b'x'; size]).unwrap();
            let f = std::fs::File::options().write(true).open(&p).unwrap();
            f.set_modified(SystemTime::now() - Duration::from_secs(age_secs))
                .unwrap();
            p
        };
        let oldest = write_aged("blive-face-1.png", 60, 300);
        let middle = write_aged("twitch-emote-2.png", 60, 200);
        let newest = write_aged("blive-emote-3.png", 60, 100);
        let pasted = write_aged("deadbeef12345678.png", 200, 500);

        prune_cache_with_cap(&dir, Duration::from_secs(3600), 120);

        assert!(!oldest.exists(), "oldest cached chat file should be pruned");
        assert!(middle.exists());
        assert!(newest.exists());
        assert!(pasted.exists(), "pasted images must never be pruned");
        let _ = std::fs::remove_dir_all(dir);
    }
}
