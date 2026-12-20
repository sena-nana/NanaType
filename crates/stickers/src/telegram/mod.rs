//! Synchronous Telegram Bot API sticker pack importer.
//! Downloaded packs feed the existing local folder pipeline (`definition::load`
//! + `cache::prepare_pack`), with Bot Tokens kept in `nanatype-platform`.

use super::{
    cache,
    definition::{self, Definition, Entry},
    util,
};
use crossbeam_channel::{Sender, unbounded};
use nanatype_net::http::{
    HttpClient, HttpClientOptions, HttpError, ProxySource, RedirectPolicy, UrlPolicy,
};
use nanatype_net::proxy::{ProxyInput, classify_proxy_or_mirror, is_valid_transport_proxy};
use nanatype_platform::secrets::SecretStore;
use serde::{Deserialize, de::DeserializeOwned};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

const TELEGRAM_API_BASE: &str = "https://api.telegram.org";
const TELEGRAM_SECRET_NAME: &str = "telegram-bot-token";
const MAX_PACK_BYTES: usize = 128 * 1024 * 1024;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct State {
    pub token_saved: bool,
    pub busy: bool,
    pub progress: Option<(usize, usize)>,
    pub error: Option<String>,
}

// Deliberately no Debug: commands may carry a bot token or proxy credentials.
pub enum Command {
    SaveToken(String),
    ClearToken,
    Download {
        pack: String,
        token: Option<String>,
        proxy: String,
    },
    Cancel,
}

pub enum Event {
    State(State),
    Downloaded(PathBuf),
}

enum TokenStore {
    Secret(SecretStore),
    #[cfg(test)]
    Memory(Arc<Mutex<Option<String>>>),
}

impl TokenStore {
    fn new(config: &Path) -> Self {
        Self::Secret(SecretStore::new(config, TELEGRAM_SECRET_NAME))
    }

    fn load(&self) -> Result<Option<String>, String> {
        match self {
            Self::Secret(store) => {
                let bytes = store.load().map_err(|e| e.to_string())?;
                Ok(bytes
                    .and_then(|b| String::from_utf8(b).ok())
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty()))
            }
            #[cfg(test)]
            Self::Memory(slot) => Ok(slot
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)),
        }
    }

    fn save(&self, token: &str) -> Result<(), String> {
        match self {
            Self::Secret(store) => store.save(token.as_bytes()).map_err(|e| e.to_string()),
            #[cfg(test)]
            Self::Memory(slot) => {
                *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(token.to_owned());
                Ok(())
            }
        }
    }

    fn clear(&self) -> Result<(), String> {
        match self {
            Self::Secret(store) => store.clear().map_err(|e| e.to_string()),
            #[cfg(test)]
            Self::Memory(slot) => {
                *slot.lock().unwrap_or_else(|e| e.into_inner()) = None;
                Ok(())
            }
        }
    }
}

type PostEvent = Box<dyn Fn(Event) + Send + 'static>;

struct WorkerInit {
    data: PathBuf,
    store: TokenStore,
    api_base: String,
    use_system_proxy: bool,
    cached_token: Option<String>,
    state: State,
    post: PostEvent,
}

pub struct Service {
    init: Mutex<Option<WorkerInit>>,
    tx: OnceLock<Sender<Command>>,
    cancelled: Arc<AtomicBool>,
}

impl Service {
    pub fn new(data: PathBuf, config: PathBuf, post: impl Fn(Event) + Send + 'static) -> Self {
        Self::with_parts(
            data,
            TokenStore::new(&config),
            TELEGRAM_API_BASE.into(),
            true,
            post,
        )
    }

    fn with_parts(
        data: PathBuf,
        store: TokenStore,
        api_base: String,
        use_system_proxy: bool,
        post: impl Fn(Event) + Send + 'static,
    ) -> Self {
        let cached_token = store
            .load()
            .ok()
            .flatten()
            .and_then(|t| validate_bot_token(&t).ok());
        let state = State {
            token_saved: cached_token.is_some(),
            ..Default::default()
        };
        if state.token_saved {
            post(Event::State(state.clone()));
        }
        Self {
            init: Mutex::new(Some(WorkerInit {
                data,
                store,
                api_base,
                use_system_proxy,
                cached_token,
                state,
                post: Box::new(post),
            })),
            tx: OnceLock::new(),
            cancelled: Arc::new(AtomicBool::new(false)),
        }
    }

    fn sender(&self) -> &Sender<Command> {
        self.tx.get_or_init(|| {
            let (tx, rx) = unbounded();
            let Some(init) = self.init.lock().unwrap_or_else(|e| e.into_inner()).take() else {
                return tx;
            };
            let flag = self.cancelled.clone();
            std::thread::Builder::new()
                .name("nanatype-telegram".into())
                .spawn(move || {
                    let post = init.post;
                    let mut worker = Worker {
                        data: init.data,
                        store: init.store,
                        api_base: init.api_base,
                        use_system_proxy: init.use_system_proxy,
                        cached_token: init.cached_token,
                        state: init.state,
                    };
                    while let Ok(command) = rx.recv() {
                        if matches!(command, Command::Cancel) {
                            continue;
                        }
                        worker.state.busy = true;
                        worker.state.error = None;
                        post(Event::State(worker.state.clone()));
                        if let Err(error) = worker.run(command, &flag, &post) {
                            worker.state.error = Some(error);
                        }
                        worker.state.busy = false;
                        worker.state.progress = None;
                        post(Event::State(worker.state.clone()));
                    }
                })
                .expect("spawn Telegram worker");
            tx
        })
    }

    pub fn send(&self, command: Command) -> Result<(), String> {
        if matches!(command, Command::Cancel) {
            self.cancelled.store(true, Ordering::Relaxed);
            Ok(())
        } else {
            self.cancelled.store(false, Ordering::Relaxed);
            self.sender()
                .send(command)
                .map_err(|_| "Telegram worker is unavailable; restart NanaType".into())
        }
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

struct Worker {
    data: PathBuf,
    store: TokenStore,
    api_base: String,
    use_system_proxy: bool,
    cached_token: Option<String>,
    state: State,
}

impl Worker {
    fn run(
        &mut self,
        command: Command,
        cancelled: &AtomicBool,
        post: &impl Fn(Event),
    ) -> Result<(), String> {
        match command {
            Command::SaveToken(raw) => {
                let token = validate_bot_token(&raw)?;
                self.cached_token = Some(token.clone());
                self.state.token_saved = true;
                self.store.save(&token)?;
            }
            Command::ClearToken => {
                self.cached_token = None;
                self.state.token_saved = false;
                self.store.clear()?;
            }
            Command::Download { pack, token, proxy } => {
                let name = pack_name(&pack)?;
                let root = self
                    .data
                    .join("stickers/telegram")
                    .join(format!("tg_{name}"));

                let inline_token = token.as_deref().map(str::trim).filter(|s| !s.is_empty());
                if let Some(raw) = inline_token {
                    let valid = validate_bot_token(raw)?;
                    self.cached_token = Some(valid.clone());
                    self.state.token_saved = true;
                    let _ = self.store.save(&valid);
                }

                if util::is_installed_pack(&root) {
                    post(Event::Downloaded(root));
                    return Ok(());
                }

                let resolved_token = if let Some(t) = self.cached_token.clone() {
                    t
                } else if let Some(loaded) = self.store.load()? {
                    let valid = validate_bot_token(&loaded)?;
                    self.cached_token = Some(valid.clone());
                    self.state.token_saved = true;
                    valid
                } else {
                    return Err("Enter a Telegram bot token first".into());
                };

                let http = build_http_client(&proxy, self.use_system_proxy)?;
                let state = &mut self.state;
                download_pack_with_http(
                    &http,
                    &self.api_base,
                    &resolved_token,
                    &proxy,
                    &name,
                    &root,
                    cancelled,
                    &|done, total| {
                        let mut next = state.clone();
                        next.progress = Some((done, total));
                        post(Event::State(next));
                    },
                )?;
                post(Event::Downloaded(root));
            }
            Command::Cancel => {}
        }
        Ok(())
    }
}

/// Validate a Telegram Bot API token (`<bot_id>:<secret>`) without hitting the network.
pub fn validate_bot_token(value: &str) -> Result<String, String> {
    let token = value.trim();
    let Some((bot_id, secret)) = token.split_once(':') else {
        return Err("Invalid Telegram bot token".into());
    };
    if bot_id.is_empty()
        || bot_id.len() > 24
        || !bot_id.bytes().all(|b| b.is_ascii_digit())
        || secret.is_empty()
        || secret.len() > 128
        || !secret
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        return Err("Invalid Telegram bot token".into());
    }
    Ok(token.to_owned())
}

/// Validate an optional proxy URL (`http://`, `https://host:port`, `socks5://`,
/// or `host:port`). Empty input returns `Ok(None)` so system/env proxies apply.
pub fn validate_proxy(value: &str) -> Result<Option<String>, String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let Some(ProxyInput::Transport(normalized)) = classify_proxy_or_mirror(trimmed) else {
        return Err(
            "Use an http:// or socks5:// proxy URL (e.g. http://127.0.0.1:7890 or socks5://127.0.0.1:7890)"
                .into(),
        );
    };
    let parsed = url::Url::parse(&normalized).map_err(|_| {
        "Use an http:// or socks5:// proxy URL (e.g. http://127.0.0.1:7890 or socks5://127.0.0.1:7890)"
    })?;
    if parsed.host_str().is_none()
        || parsed.port().is_none()
        || !matches!(parsed.path(), "" | "/")
        || parsed.query().is_some()
        || parsed.fragment().is_some()
        || !is_valid_transport_proxy(&normalized)
    {
        return Err(
            "Use an http:// or socks5:// proxy URL (e.g. http://127.0.0.1:7890 or socks5://127.0.0.1:7890)"
                .into(),
        );
    }
    Ok(Some(normalized))
}

/// Names are case-insensitive Telegram short names, never filesystem paths.
pub fn pack_name(value: &str) -> Result<String, String> {
    let value = value.trim();
    let candidate = if value.starts_with("t.me/")
        || value.starts_with("telegram.me/")
        || value.starts_with("T.ME/")
        || value.starts_with("TELEGRAM.ME/")
    {
        format!("https://{value}")
    } else {
        value.to_owned()
    };
    let name = if candidate.contains("://") {
        let url = url::Url::parse(&candidate).map_err(|_| "Invalid Telegram sticker link")?;
        if url.scheme() == "tg" && url.host_str() == Some("addstickers") {
            url.query_pairs()
                .find(|(k, _)| k == "set")
                .map(|(_, v)| v.into_owned())
        } else if url.scheme() == "https"
            && matches!(url.host_str(), Some("t.me" | "telegram.me"))
            && url.port().is_none()
            && url.username().is_empty()
        {
            url.path()
                .strip_prefix("/addstickers/")
                .map(|s| s.trim_end_matches('/').into())
        } else {
            None
        }
        .ok_or("Use a t.me/addstickers link or sticker pack name")?
    } else {
        candidate
    };
    if name.is_empty()
        || name.len() > 64
        || !name.as_bytes()[0].is_ascii_alphabetic()
        || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return Err("Invalid Telegram sticker pack name".into());
    }
    Ok(name.to_ascii_lowercase())
}

fn redact_secrets(text: &str, token: &str, proxy: &str) -> String {
    let mut out = text.to_owned();
    let token = token.trim();
    if !token.is_empty() {
        out = out.replace(token, "[REDACTED]");
    }
    let proxy = proxy.trim();
    if !proxy.is_empty()
        && let Ok(url) = url::Url::parse(proxy)
        && let Some(password) = url.password()
        && !password.is_empty()
    {
        if !url.username().is_empty() {
            out = out.replace(&format!("{}:{password}@", url.username()), "[REDACTED]@");
        }
        out = out.replace(password, "[REDACTED]");
    }
    out
}

fn build_http_client(proxy: &str, use_system_proxy: bool) -> Result<HttpClient, String> {
    // The app's one proxy setting may hold a GitHub mirror prefix instead,
    // which means nothing to Telegram: fall back to the system proxy then.
    let explicit = match classify_proxy_or_mirror(proxy) {
        Some(ProxyInput::MirrorPrefix(_)) => None,
        _ => validate_proxy(proxy)?,
    };
    let proxy_source = if let Some(url) = explicit {
        ProxySource::Resolve {
            inputs: vec![url],
            use_system_proxy: false,
        }
    } else if use_system_proxy {
        ProxySource::Resolve {
            inputs: Vec::new(),
            use_system_proxy: true,
        }
    } else {
        ProxySource::Direct
    };
    Ok(HttpClient::new(HttpClientOptions {
        proxy: proxy_source,
        timeout_connect: Some(Duration::from_secs(10)),
        timeout_recv_response: Some(Duration::from_secs(30)),
        timeout_recv_body: Some(Duration::from_secs(30)),
        timeout_global: Some(Duration::from_secs(60)),
        default_redirects: RedirectPolicy::None,
        http_status_as_error: false,
        ..Default::default()
    }))
}

#[derive(Debug, Deserialize)]
struct BotReply<T> {
    ok: bool,
    result: Option<T>,
    description: Option<String>,
}

#[derive(Debug, Deserialize)]
struct BotStickerSet {
    title: String,
    #[serde(default)]
    sticker_type: Option<String>,
    #[serde(default)]
    contains_masks: bool,
    #[serde(default)]
    stickers: Vec<BotSticker>,
}

#[derive(Debug, Deserialize)]
struct BotSticker {
    file_id: String,
    file_unique_id: String,
    #[serde(default)]
    r#type: Option<String>,
    #[serde(default)]
    is_animated: bool,
    #[serde(default)]
    is_video: bool,
    #[serde(default)]
    emoji: Option<String>,
    #[serde(default)]
    file_size: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct BotFile {
    #[serde(default)]
    file_size: Option<u64>,
    file_path: Option<String>,
}

fn api_get<T: DeserializeOwned>(
    http: &HttpClient,
    api_base: &str,
    token: &str,
    proxy: &str,
    method_and_query: &str,
    cancelled: &AtomicBool,
) -> Result<T, String> {
    if cancelled.load(Ordering::Relaxed) {
        return Err("Cancelled".into());
    }
    let base = api_base.trim_end_matches('/');
    let url = format!("{base}/bot{token}/{method_and_query}");
    let resp = http
        .get_response_limited(
            &url,
            definition::MAX_DEFINITION,
            &[],
            RedirectPolicy::None,
            UrlPolicy::Any,
        )
        .map_err(|e| {
            if cancelled.load(Ordering::Relaxed) {
                "Cancelled".into()
            } else if matches!(e, HttpError::TooLarge(_)) {
                "Telegram API response exceeds 2 MiB".into()
            } else {
                redact_secrets(&e.to_string(), token, proxy)
            }
        })?;
    if cancelled.load(Ordering::Relaxed) {
        return Err("Cancelled".into());
    }
    let status = resp.status;
    let bytes = resp.body;
    if let Ok(reply) = serde_json::from_slice::<BotReply<T>>(&bytes) {
        if reply.ok
            && let Some(result) = reply.result
        {
            return Ok(result);
        }
        let desc = reply
            .description
            .as_deref()
            .filter(|d| !d.is_empty())
            .unwrap_or("Telegram Bot API request failed");
        return Err(redact_secrets(desc, token, proxy));
    }
    if status >= 400 {
        return Err(format!("Telegram HTTP error {status}"));
    }
    Err("Invalid response from Telegram Bot API".into())
}

fn validate_file_path(raw: Option<&str>) -> Result<String, String> {
    let path = raw
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or("Telegram sticker file missing")?;
    if path.starts_with('/')
        || path.contains('\\')
        || path.contains("..")
        || path.contains("://")
        || path.contains(['?', '#'])
        || path.bytes().any(|b| b.is_ascii_control() || b == b' ')
    {
        return Err("Invalid Telegram file path".into());
    }
    Ok(path.to_owned())
}

fn fetch_file(
    http: &HttpClient,
    api_base: &str,
    token: &str,
    proxy: &str,
    file_path: &str,
    expected_size: Option<u64>,
    cancelled: &AtomicBool,
) -> Result<Vec<u8>, String> {
    if cancelled.load(Ordering::Relaxed) {
        return Err("Cancelled".into());
    }
    let base = api_base.trim_end_matches('/');
    let url = format!("{base}/file/bot{token}/{file_path}");
    let resp = http
        .get_response_limited(
            &url,
            cache::MAX_SOURCE,
            &[],
            RedirectPolicy::None,
            UrlPolicy::Any,
        )
        .map_err(|e| {
            if cancelled.load(Ordering::Relaxed) {
                "Cancelled".into()
            } else if matches!(e, HttpError::TooLarge(_)) {
                "Telegram sticker exceeds 8 MiB".into()
            } else {
                redact_secrets(&e.to_string(), token, proxy)
            }
        })?;
    if cancelled.load(Ordering::Relaxed) {
        return Err("Cancelled".into());
    }
    if resp.status != 200 {
        return Err(format!("Telegram HTTP error {}", resp.status));
    }
    let bytes = resp.body;
    if bytes.is_empty() {
        return Err("Telegram sticker file missing".into());
    }
    if let Some(exp) = expected_size
        && bytes.len() as u64 != exp
    {
        return Err("Incomplete Telegram sticker download".into());
    }
    Ok(bytes)
}

fn encode_query(value: &str) -> String {
    url::form_urlencoded::byte_serialize(value.as_bytes()).collect()
}

fn sanitize_entry_id(unique_id: &str, index: usize, used: &mut HashSet<String>) -> String {
    let base: String = unique_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
        .take(64)
        .collect();
    let stem = if base.is_empty() {
        format!("sticker_{}", index + 1)
    } else {
        base
    };
    if used.insert(stem.clone()) {
        return stem;
    }
    let dedup = format!("{stem}_{}", index + 1);
    used.insert(dedup.clone());
    dedup
}

#[allow(clippy::too_many_arguments)]
fn download_pack_with_http(
    http: &HttpClient,
    api_base: &str,
    token: &str,
    proxy: &str,
    name: &str,
    root: &Path,
    cancelled: &AtomicBool,
    progress: &impl Fn(usize, usize),
) -> Result<(), String> {
    if util::is_installed_pack(root) {
        return Ok(());
    }
    let set: BotStickerSet = api_get(
        http,
        api_base,
        token,
        proxy,
        &format!("getStickerSet?name={}", encode_query(name)),
        cancelled,
    )?;
    if set.contains_masks
        || set.sticker_type.as_deref().is_some_and(|t| t != "regular")
        || set.stickers.is_empty()
        || set.stickers.len() > definition::MAX_STICKERS
    {
        return Err("Choose a regular Telegram sticker pack".into());
    }
    let parent = root.parent().ok_or("Missing Telegram download directory")?;
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let stage = util::StageDir::new(parent.join(format!("tg_{name}.part")))?;
    let mut definition = Definition {
        title: set.title.clone(),
        author: String::new(),
        license: String::new(),
        repository: Some(format!("https://t.me/addstickers/{name}")),
        entries: Vec::new(),
    };
    let mut used_ids = HashSet::new();
    let mut total_bytes = 0usize;
    let total = set.stickers.len();
    progress(0, total);
    for (i, sticker) in set.stickers.into_iter().enumerate() {
        if cancelled.load(Ordering::Relaxed) {
            return Err("Cancelled".into());
        }
        if sticker.r#type.as_deref().is_some_and(|t| t != "regular") {
            return Err("Choose a regular Telegram sticker pack".into());
        }
        if let Some(size) = sticker.file_size {
            if size == 0 {
                return Err("Telegram sticker file missing".into());
            }
            if size > cache::MAX_SOURCE {
                return Err("Telegram sticker exceeds 8 MiB".into());
            }
        }
        let ext = if sticker.is_animated {
            "tgs"
        } else if sticker.is_video {
            "webm"
        } else {
            "webp"
        };
        let file: BotFile = api_get(
            http,
            api_base,
            token,
            proxy,
            &format!("getFile?file_id={}", encode_query(&sticker.file_id)),
            cancelled,
        )?;
        let file_path = validate_file_path(file.file_path.as_deref())?;
        let expected_size = file.file_size.or(sticker.file_size);
        if let Some(size) = expected_size {
            if size == 0 {
                return Err("Telegram sticker file missing".into());
            }
            if size > cache::MAX_SOURCE {
                return Err("Telegram sticker exceeds 8 MiB".into());
            }
        }
        let bytes = fetch_file(
            http,
            api_base,
            token,
            proxy,
            &file_path,
            expected_size,
            cancelled,
        )?;
        total_bytes += bytes.len();
        if total_bytes > MAX_PACK_BYTES {
            return Err("Telegram pack exceeds 128 MiB".into());
        }
        let id = sanitize_entry_id(&sticker.file_unique_id, i, &mut used_ids);
        let title = sticker
            .emoji
            .filter(|e| !e.trim().is_empty())
            .unwrap_or_else(|| id.clone());
        let path = PathBuf::from(format!("{id}.{ext}"));
        fs::write(stage.path().join(&path), bytes).map_err(|e| e.to_string())?;
        definition.entries.push(Entry {
            lib: format!("tg_{name}"),
            name: id,
            title,
            translations: BTreeMap::new(),
            pack_title: set.title.clone(),
            path,
            height_em: 1.6,
        });
        progress(i + 1, total);
    }
    fs::write(
        stage.path().join(definition::MANIFEST),
        serde_json::to_vec_pretty(&definition).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    fs::write(
        stage.path().join("SOURCE.txt"),
        format!(
            "{}\n{}\nSticker rights belong to their respective creators.\n",
            set.title,
            definition.repository.as_deref().unwrap_or_default()
        ),
    )
    .map_err(|e| e.to_string())?;
    if cancelled.load(Ordering::Relaxed) {
        return Err("Cancelled".into());
    }
    if root.exists() {
        return Err("Incomplete Telegram pack folder exists; move it aside before retrying".into());
    }
    stage.commit(root)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::TcpListener,
    };

    const TEST_TOKEN: &str = "123456:test-bot-token_ABC";

    fn scratch(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("nanatype-tg-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        root
    }

    fn read_http_request_target(stream: &mut std::net::TcpStream) -> String {
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut buf = [0u8; 4096];
        let mut total = 0;
        loop {
            let n = stream.read(&mut buf[total..]).unwrap();
            if n == 0 {
                break;
            }
            total += n;
            if buf[..total].windows(4).any(|w| w == b"\r\n\r\n") || total == buf.len() {
                break;
            }
        }
        let req = String::from_utf8_lossy(&buf[..total]);
        req.lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .unwrap_or_default()
            .to_owned()
    }

    fn send_http(stream: &mut std::net::TcpStream, status: u16, content_type: &str, body: &[u8]) {
        write!(
            stream,
            "HTTP/1.1 {status} OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .unwrap();
        stream.write_all(body).unwrap();
    }

    #[test]
    fn links_tokens_and_proxy_inputs_are_validated_before_network_access() {
        for input in [
            "Cats",
            "https://t.me/addstickers/Cats",
            "https://t.me/addstickers/Cats/",
            "https://telegram.me/addstickers/Cats",
            "t.me/addstickers/Cats",
            "tg://addstickers?set=Cats",
        ] {
            assert_eq!(pack_name(input).unwrap(), "cats", "{input}");
        }
        for input in [
            "",
            "../cats",
            "https://evil.test/addstickers/cats",
            "https://t.me/addstickers/a/b",
            "https://t.me/addemoji/cats",
            "https://t.me/addstickers/",
            "t.me/addemoji/cats",
            "猫",
        ] {
            assert!(pack_name(input).is_err(), "{input}");
        }

        assert_eq!(
            validate_bot_token(" 123456789:AAHdqTcvCH1vGWJxfSeofSAs0K5PALDsaw ").unwrap(),
            "123456789:AAHdqTcvCH1vGWJxfSeofSAs0K5PALDsaw"
        );
        assert_eq!(validate_bot_token(TEST_TOKEN).unwrap(), TEST_TOKEN);
        for bad in [
            "",
            "not-a-token",
            "abc:secret",
            "123:bad/path",
            "123:bad?q=1",
            "123:bad token",
        ] {
            assert!(validate_bot_token(bad).is_err(), "{bad}");
        }

        assert_eq!(validate_proxy("").unwrap(), None);
        assert!(validate_proxy("socks5://127.0.0.1:7890").unwrap().is_some());
        assert!(
            validate_proxy("socks5://user:pass@localhost:1080")
                .unwrap()
                .is_some()
        );
        assert_eq!(
            validate_proxy("http://127.0.0.1:7890").unwrap().as_deref(),
            Some("http://127.0.0.1:7890")
        );
        assert_eq!(
            validate_proxy("127.0.0.1:7890").unwrap().as_deref(),
            Some("http://127.0.0.1:7890")
        );
        for bad in [
            "https://gh-proxy.com/",
            "socks5://localhost",
            "socks5://localhost:1080/path",
            "ftp://127.0.0.1:21",
        ] {
            assert!(validate_proxy(bad).is_err(), "{bad}");
        }
        // The shared proxy setting may hold a GitHub mirror prefix: Telegram
        // then goes through the system proxy instead of failing.
        assert!(build_http_client("https://gh-proxy.com/", true).is_ok());
        assert!(build_http_client("socks5://localhost", true).is_err());
    }

    #[test]
    fn bot_api_downloads_stickers_atomically_and_reuses_local_import_pipeline() {
        use super::super::{Manager, Phase as PackPhase, formats::tests::fixture};

        let webp = fixture("webp");
        let tgs = fixture("tgs");
        let webm = fixture("webm");
        let files = [webp.clone(), tgs.clone(), webm.clone()];

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let api_base = format!("http://{}", listener.local_addr().unwrap());
        let server_files = files.clone();
        let server = std::thread::spawn(move || {
            let mut requests = Vec::new();
            // 1 getStickerSet + 3 * (getFile + file download) = 7 requests
            for _ in 0..7 {
                let (mut stream, _) = listener.accept().unwrap();
                let target = read_http_request_target(&mut stream);
                requests.push(target.clone());
                if target == format!("/bot{TEST_TOKEN}/getStickerSet?name=testpack") {
                    let body = serde_json::json!({
                        "ok": true,
                        "result": {
                            "name": "TestPack",
                            "title": "Test pack",
                            "sticker_type": "regular",
                            "stickers": [
                                {
                                    "file_id": "fid_1",
                                    "file_unique_id": "uid_1",
                                    "type": "regular",
                                    "is_animated": false,
                                    "is_video": false,
                                    "emoji": "🐱",
                                    "file_size": server_files[0].len()
                                },
                                {
                                    "file_id": "fid_2",
                                    "file_unique_id": "uid_2",
                                    "type": "regular",
                                    "is_animated": true,
                                    "is_video": false,
                                    "emoji": "✨",
                                    "file_size": server_files[1].len()
                                },
                                {
                                    "file_id": "fid_3",
                                    "file_unique_id": "uid_3",
                                    "type": "regular",
                                    "is_animated": false,
                                    "is_video": true,
                                    "file_size": server_files[2].len()
                                }
                            ]
                        }
                    });
                    send_http(
                        &mut stream,
                        200,
                        "application/json",
                        &serde_json::to_vec(&body).unwrap(),
                    );
                } else if let Some(rest) =
                    target.strip_prefix(&format!("/bot{TEST_TOKEN}/getFile?file_id=fid_"))
                {
                    let idx: usize = rest.parse::<usize>().unwrap() - 1;
                    let ext = ["webp", "tgs", "webm"][idx];
                    let body = serde_json::json!({
                        "ok": true,
                        "result": {
                            "file_id": format!("fid_{}", idx + 1),
                            "file_unique_id": format!("uid_{}", idx + 1),
                            "file_size": server_files[idx].len(),
                            "file_path": format!("stickers/file_{}.{ext}", idx + 1)
                        }
                    });
                    send_http(
                        &mut stream,
                        200,
                        "application/json",
                        &serde_json::to_vec(&body).unwrap(),
                    );
                } else if let Some(rest) =
                    target.strip_prefix(&format!("/file/bot{TEST_TOKEN}/stickers/file_"))
                {
                    let idx = rest.split('.').next().unwrap().parse::<usize>().unwrap() - 1;
                    send_http(
                        &mut stream,
                        200,
                        "application/octet-stream",
                        &server_files[idx],
                    );
                } else {
                    panic!("unexpected mock Bot API request: {target}");
                }
            }
            requests
        });

        let base = scratch("bot-download");
        let memory_token = Arc::new(Mutex::new(None));
        let (tx, rx) = unbounded();
        let service = Service::with_parts(
            base.clone(),
            TokenStore::Memory(Arc::clone(&memory_token)),
            api_base,
            false,
            move |event| {
                let _ = tx.send(event);
            },
        );

        service.send(Command::SaveToken(TEST_TOKEN.into())).unwrap();
        loop {
            if let Event::State(state) = rx.recv_timeout(Duration::from_secs(5)).unwrap()
                && !state.busy
            {
                assert!(state.token_saved);
                assert_eq!(state.error, None);
                break;
            }
        }
        assert_eq!(memory_token.lock().unwrap().as_deref(), Some(TEST_TOKEN));

        service
            .send(Command::Download {
                pack: "https://t.me/addstickers/TestPack".into(),
                token: None,
                proxy: String::new(),
            })
            .unwrap();

        let mut progress_steps = Vec::new();
        let mut downloaded_root = None;
        loop {
            match rx.recv_timeout(Duration::from_secs(10)).unwrap() {
                Event::State(state) => {
                    if let Some(p) = state.progress {
                        progress_steps.push(p);
                    }
                    if !state.busy {
                        assert_eq!(state.error, None);
                        break;
                    }
                }
                Event::Downloaded(path) => downloaded_root = Some(path),
            }
        }
        let requests = server.join().unwrap();
        assert_eq!(requests.len(), 7);
        assert_eq!(progress_steps, vec![(0, 3), (1, 3), (2, 3), (3, 3)]);

        let root = downloaded_root.expect("Downloaded event");
        assert_eq!(root, base.join("stickers/telegram/tg_testpack"));

        // Reusing a complete installed pack must not make even one HTTP request.
        service
            .send(Command::Download {
                pack: "TestPack".into(),
                token: None,
                proxy: String::new(),
            })
            .unwrap();
        let mut reused_root = None;
        loop {
            match rx.recv_timeout(Duration::from_secs(5)).unwrap() {
                Event::State(state) if !state.busy => {
                    assert_eq!(state.error, None);
                    break;
                }
                Event::State(_) => {}
                Event::Downloaded(path) => reused_root = Some(path),
            }
        }
        assert_eq!(reused_root.as_ref(), Some(&root));

        service.send(Command::ClearToken).unwrap();
        loop {
            if let Event::State(state) = rx.recv_timeout(Duration::from_secs(5)).unwrap()
                && !state.busy
            {
                assert!(!state.token_saved);
                assert_eq!(state.error, None);
                break;
            }
        }
        assert!(memory_token.lock().unwrap().is_none());

        let def = definition::load(&root).unwrap();
        assert_eq!(def.entries.len(), 3);
        assert_eq!(def.entries[0].lib, "tg_testpack");
        assert_eq!(def.entries[0].title, "🐱");
        assert_eq!(def.entries[2].title, "uid_3");
        assert_eq!(
            def.repository.as_deref(),
            Some("https://t.me/addstickers/testpack")
        );
        assert!(root.join("SOURCE.txt").is_file());

        let (mtx, mrx) = unbounded();
        let mut manager = Manager::new(&base, move |event| {
            mtx.send(event).unwrap();
        });
        manager.sync(&[root.display().to_string()]);
        loop {
            let event = mrx.recv_timeout(Duration::from_secs(20)).unwrap();
            let completed = matches!(event, super::super::Event::Done { .. });
            manager.accept(event);
            if completed {
                break;
            }
        }
        let canonical = super::super::folder(&root);
        assert_eq!(
            manager
                .rows
                .iter()
                .find(|r| r.root == canonical)
                .unwrap()
                .phase,
            PackPhase::Ready
        );
        let imported = &manager.loaded[&canonical];
        assert_eq!(
            imported
                .images
                .iter()
                .map(|c| c.animated())
                .collect::<Vec<_>>(),
            [false, true, true]
        );
        let cancelled = AtomicBool::new(false);
        for (entry, cached) in imported.definition.entries.iter().zip(&imported.images) {
            let reused = cache::prepare(
                &canonical.join(&entry.path),
                &base.join("media/stickers"),
                &cancelled,
            )
            .unwrap();
            assert_eq!(cached.key, reused.key);
        }

        drop(manager);
        drop(service);
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn bot_api_cancellation_and_errors_leave_no_partial_pack_and_redact_secrets() {
        let base = scratch("bot-cancel");
        let root = base.join("stickers/telegram/tg_testpack");
        let http = build_http_client("", false).unwrap();

        // Cancellation before completion must leave no folder or .part behind.
        let cancelled = AtomicBool::new(true);
        let err = download_pack_with_http(
            &http,
            "http://127.0.0.1:9",
            TEST_TOKEN,
            "",
            "testpack",
            &root,
            &cancelled,
            &|_, _| {},
        )
        .unwrap_err();
        assert_eq!(err, "Cancelled");
        assert!(!root.exists());
        assert!(!root.with_extension("part").exists());

        // Custom emoji / mask sticker sets must be rejected cleanly.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let api_base = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = read_http_request_target(&mut stream);
            let body = serde_json::json!({
                "ok": true,
                "result": {
                    "name": "EmojiPack",
                    "title": "Emoji",
                    "sticker_type": "custom_emoji",
                    "stickers": []
                }
            });
            send_http(
                &mut stream,
                200,
                "application/json",
                &serde_json::to_vec(&body).unwrap(),
            );
        });
        let err = download_pack_with_http(
            &http,
            &api_base,
            TEST_TOKEN,
            "",
            "emojipack",
            &root,
            &AtomicBool::new(false),
            &|_, _| {},
        )
        .unwrap_err();
        assert_eq!(err, "Choose a regular Telegram sticker pack");
        server.join().unwrap();
        assert!(!root.exists());

        // SOCKS5 proxy failure must route via proxy and never leak proxy password or bot token.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let proxy = format!("socks5://user:secret@{}", listener.local_addr().unwrap());
        let proxy_server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(10)))
                .unwrap();
            let mut header = [0; 2];
            stream.read_exact(&mut header).unwrap();
            assert_eq!(header[0], 5);
            let mut methods = vec![0; header[1] as usize];
            stream.read_exact(&mut methods).unwrap();
            assert!(methods.contains(&2));
            stream.write_all(&[5, 2]).unwrap();
            stream.read_exact(&mut header).unwrap();
            assert_eq!(header[0], 1);
            let mut user = vec![0; header[1] as usize];
            stream.read_exact(&mut user).unwrap();
            assert_eq!(user, b"user");
            let mut length = [0];
            stream.read_exact(&mut length).unwrap();
            let mut password = vec![0; length[0] as usize];
            stream.read_exact(&mut password).unwrap();
            assert_eq!(password, b"secret");
            stream.write_all(&[1, 0]).unwrap();
            let mut connect = [0; 10];
            let _ = stream.read(&mut connect);
            stream.write_all(&[5, 5, 0, 1, 0, 0, 0, 0, 0, 0]).unwrap();
        });
        let (tx, rx) = unbounded();
        let service = Service::with_parts(
            base.clone(),
            TokenStore::Memory(Arc::new(Mutex::new(Some(TEST_TOKEN.into())))),
            "http://198.51.100.1:80".into(),
            false,
            move |event| {
                let _ = tx.send(event);
            },
        );
        service
            .send(Command::Download {
                pack: "cats".into(),
                token: None,
                proxy,
            })
            .unwrap();
        let mut saw_busy = false;
        loop {
            if let Event::State(state) = rx.recv_timeout(Duration::from_secs(15)).unwrap() {
                if state.busy {
                    saw_busy = true;
                } else if saw_busy {
                    let error = state.error.expect("proxy failure must be visible");
                    assert!(!error.contains("secret"), "proxy password leaked: {error}");
                    assert!(!error.contains(TEST_TOKEN), "bot token leaked: {error}");
                    break;
                }
            }
        }
        proxy_server.join().unwrap();
        drop(service);
        let _ = fs::remove_dir_all(base);
    }
}
