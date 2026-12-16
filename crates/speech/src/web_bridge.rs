//! Loopback Web Speech API bridge: runs a local single-session HTTP page that uses the
//! user's browser vendor online speech recognition (`SpeechRecognition` / `webkitSpeechRecognition`)
//! and forwards interim/final transcripts back to NanaType.

use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{
    Arc, Mutex, RwLock,
    atomic::{AtomicBool, Ordering},
};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use polling::{Events, Poller};
use serde::Deserialize;

use crate::{
    Activity, Backend, Deliver, Error, Event, Result, SpeechStyleConfig, style::SpeechStyleProfile,
};

const MAX_BODY_BYTES: usize = 64 * 1024;
const MAX_HEADER_BYTES: usize = 16 * 1024;
const MAX_BRIDGE_CONNECTIONS: usize = 8;

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum WebEvent {
    Ready,
    #[serde(alias = "audio_start")]
    SpeechStart,
    #[serde(alias = "audio_end")]
    SpeechEnd,
    Partial {
        text: String,
    },
    Final {
        text: String,
    },
    SessionEnd,
    Error {
        code: String,
        #[serde(default)]
        message: String,
    },
    Stop,
}

struct BridgeState {
    generation: u64,
    style_settings: SpeechStyleConfig,
    style: Arc<RwLock<SpeechStyleProfile>>,
    activity: Arc<Mutex<Activity>>,
    deliver: Deliver,
    next_id: u64,
    current_id: Option<u64>,
    sent_ready: bool,
}

struct BridgeShared {
    token: String,
    html: String,
    poller: Arc<Poller>,
    cancel: Arc<AtomicBool>,
    state: Mutex<BridgeState>,
    fatal: Mutex<Option<Error>>,
}

struct WakeGuard<'a>(&'a Arc<Mutex<Option<Arc<Poller>>>>);

impl Drop for WakeGuard<'_> {
    fn drop(&mut self) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

struct ListenerGuard<'a> {
    listener: &'a TcpListener,
    poller: &'a Poller,
}

impl Drop for ListenerGuard<'_> {
    fn drop(&mut self) {
        let _ = self.poller.delete(self.listener);
    }
}

impl BridgeState {
    fn alloc_utterance(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        {
            let mut a = self.activity.lock().unwrap_or_else(|e| e.into_inner());
            a.pending += 1;
            a.speaking = true;
            a.last_voice = Some(Instant::now());
        }
        (self.deliver)(self.generation, Event::Pending(id));
        self.current_id = Some(id);
        id
    }

    fn flush_open_utterance(&mut self) {
        let mut a = self.activity.lock().unwrap_or_else(|e| e.into_inner());
        a.speaking = false;
        if let Some(id) = self.current_id.take() {
            a.pending = a.pending.saturating_sub(1);
            drop(a);
            (self.deliver)(self.generation, Event::Final(id, String::new()));
        }
    }

    fn handle_event(&mut self, event: WebEvent) -> Result<bool> {
        match event {
            WebEvent::Ready => {
                if !self.sent_ready {
                    self.sent_ready = true;
                    (self.deliver)(self.generation, Event::Ready(Backend::Web));
                }
                Ok(true)
            }
            WebEvent::SpeechStart => {
                if !self.sent_ready {
                    self.sent_ready = true;
                    (self.deliver)(self.generation, Event::Ready(Backend::Web));
                }
                let mut a = self.activity.lock().unwrap_or_else(|e| e.into_inner());
                a.speaking = true;
                a.last_voice = Some(Instant::now());
                Ok(true)
            }
            WebEvent::SpeechEnd => {
                let mut a = self.activity.lock().unwrap_or_else(|e| e.into_inner());
                a.speaking = false;
                a.last_voice = Some(Instant::now());
                Ok(true)
            }
            WebEvent::Partial { text } => {
                if !self.sent_ready {
                    self.sent_ready = true;
                    (self.deliver)(self.generation, Event::Ready(Backend::Web));
                }
                let id = match self.current_id {
                    Some(id) => id,
                    None => self.alloc_utterance(),
                };
                {
                    let mut a = self.activity.lock().unwrap_or_else(|e| e.into_inner());
                    a.speaking = true;
                    a.last_voice = Some(Instant::now());
                }
                (self.deliver)(self.generation, Event::Partial(id, text));
                Ok(true)
            }
            WebEvent::Final { text } => {
                if !self.sent_ready {
                    self.sent_ready = true;
                    (self.deliver)(self.generation, Event::Ready(Backend::Web));
                }
                let id = match self.current_id.take() {
                    Some(id) => id,
                    None => self.alloc_utterance(),
                };
                {
                    let mut a = self.activity.lock().unwrap_or_else(|e| e.into_inner());
                    a.pending = a.pending.saturating_sub(1);
                    a.speaking = false;
                    a.last_voice = Some(Instant::now());
                }
                let processed = self
                    .style
                    .read()
                    .unwrap_or_else(|e| e.into_inner())
                    .post_process(&text, &self.style_settings);
                (self.deliver)(self.generation, Event::Final(id, processed));
                Ok(true)
            }
            WebEvent::SessionEnd => {
                self.flush_open_utterance();
                Ok(true)
            }
            WebEvent::Error { code, message } => match code.as_str() {
                "network" | "service-not-allowed" => Err(Error::key("speech-web-network-blocked")),
                "not-allowed" | "permission-denied" => Err(Error::key("speech-permission")),
                "audio-capture" => Err(Error::key("speech-device-error")),
                "language-not-supported" => Err(Error::key("speech-language-unavailable")),
                "unsupported" => Err(Error::key("speech-web-unsupported")),
                other => Err(Error::detail(
                    "speech-system-error",
                    if message.trim().is_empty() {
                        other.to_owned()
                    } else {
                        message
                    },
                )),
            },
            WebEvent::Stop => {
                self.flush_open_utterance();
                Ok(false)
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn run(
    language: &str,
    style_settings: SpeechStyleConfig,
    style: Arc<RwLock<SpeechStyleProfile>>,
    generation: u64,
    cancel: &Arc<AtomicBool>,
    activity: &Arc<Mutex<Activity>>,
    wake_slot: &Arc<Mutex<Option<Arc<Poller>>>>,
    deliver: &Deliver,
) -> Result<()> {
    let mut token_bytes = [0u8; 16];
    getrandom::fill(&mut token_bytes).map_err(|e| Error::detail("speech-system-error", e))?;
    let mut token = String::with_capacity(32);
    for b in token_bytes {
        use std::fmt::Write;
        let _ = write!(token, "{b:02x}");
    }

    let listener =
        TcpListener::bind("127.0.0.1:0").map_err(|e| Error::detail("speech-system-error", e))?;
    listener
        .set_nonblocking(true)
        .map_err(|e| Error::detail("speech-system-error", e))?;
    let addr = listener
        .local_addr()
        .map_err(|e| Error::detail("speech-system-error", e))?;
    let poller = Arc::new(Poller::new().map_err(|e| Error::detail("speech-system-error", e))?);
    // SAFETY: `listener_guard` deletes `listener` from `poller` before returning.
    unsafe { poller.add(&listener, polling::Event::readable(0)) }
        .map_err(|e| Error::detail("speech-system-error", e))?;
    let _listener_guard = ListenerGuard {
        listener: &listener,
        poller: &poller,
    };
    *wake_slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::clone(&poller));
    let _wake_guard = WakeGuard(wake_slot);

    let shared = Arc::new(BridgeShared {
        token: token.clone(),
        html: render_bridge_html(language),
        poller: Arc::clone(&poller),
        cancel: Arc::clone(cancel),
        state: Mutex::new(BridgeState {
            generation,
            style_settings,
            style,
            activity: activity.clone(),
            deliver: deliver.clone(),
            next_id: 1,
            current_id: None,
            sent_ready: false,
        }),
        fatal: Mutex::new(None),
    });

    let url = format!("http://127.0.0.1:{}/?token={token}", addr.port());
    deliver(generation, Event::WebBridge(url));

    let mut handles: Vec<JoinHandle<()>> = Vec::new();
    let mut events = Events::new();
    let mut accept_err = None;
    'outer: while !cancel.load(Ordering::Acquire) {
        loop {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    if cancel.load(Ordering::Acquire) {
                        break 'outer;
                    }
                    let _ = stream.set_nonblocking(false);
                    handles.retain(|h| !h.is_finished());
                    if handles.len() >= MAX_BRIDGE_CONNECTIONS {
                        let _ = stream.set_write_timeout(Some(Duration::from_millis(200)));
                        let _ = write_response(
                            &mut stream,
                            "503 Service Unavailable",
                            "text/plain; charset=utf-8",
                            b"busy",
                        );
                        continue;
                    }
                    let shared = Arc::clone(&shared);
                    if let Ok(handle) = std::thread::Builder::new()
                        .name("nanatype-web-bridge-conn".into())
                        .spawn(move || {
                            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                            let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
                            handle_connection_shared(&mut stream, &shared);
                        })
                    {
                        handles.push(handle);
                    }
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) => {
                    accept_err = Some(Error::detail("speech-system-error", e));
                    break 'outer;
                }
            }
        }
        if cancel.load(Ordering::Acquire) {
            break;
        }
        if let Err(e) = poller.modify(&listener, polling::Event::readable(0)) {
            accept_err = Some(Error::detail("speech-system-error", e));
            break;
        }
        events.clear();
        if let Err(e) = poller.wait(&mut events, None) {
            accept_err = Some(Error::detail("speech-system-error", e));
            break;
        }
    }
    for handle in handles {
        let _ = handle.join();
    }
    if let Some(err) = shared
        .fatal
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
    {
        return Err(err);
    }
    if let Some(err) = accept_err {
        return Err(err);
    }
    Ok(())
}

fn handle_connection_shared(stream: &mut TcpStream, shared: &BridgeShared) {
    let Ok((method, target, hdr_token, body)) = read_http_request(stream) else {
        return;
    };
    let (path, query_token) = split_target(&target);
    let token = hdr_token.as_deref().or(query_token);
    if token != Some(shared.token.as_str()) {
        let _ = write_response(
            stream,
            "403 Forbidden",
            "text/plain; charset=utf-8",
            b"forbidden",
        );
        return;
    }

    let cancelled = shared.cancel.load(Ordering::Acquire);
    match (method.as_str(), path) {
        ("GET", "/") => {
            let _ = write_response(
                stream,
                "200 OK",
                "text/html; charset=utf-8",
                shared.html.as_bytes(),
            );
        }
        ("GET", "/status") => {
            let payload = if cancelled {
                r#"{"active":false}"#
            } else {
                r#"{"active":true}"#
            };
            let _ = write_response(
                stream,
                "200 OK",
                "application/json; charset=utf-8",
                payload.as_bytes(),
            );
        }
        ("POST", "/event") => match serde_json::from_slice::<WebEvent>(&body) {
            Ok(ev) => {
                let res = shared
                    .state
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .handle_event(ev);
                match res {
                    Ok(keep_running) => {
                        let payload = if keep_running && !cancelled {
                            r#"{"active":true}"#
                        } else {
                            r#"{"active":false}"#
                        };
                        let _ = write_response(
                            stream,
                            "200 OK",
                            "application/json; charset=utf-8",
                            payload.as_bytes(),
                        );
                        if !keep_running {
                            shared.cancel.store(true, Ordering::Release);
                            let _ = shared.poller.notify();
                        }
                    }
                    Err(err) => {
                        let _ = write_response(
                            stream,
                            "200 OK",
                            "application/json; charset=utf-8",
                            br#"{"active":false}"#,
                        );
                        let mut fatal = shared.fatal.lock().unwrap_or_else(|e| e.into_inner());
                        if fatal.is_none() {
                            *fatal = Some(err);
                        }
                        shared.cancel.store(true, Ordering::Release);
                        let _ = shared.poller.notify();
                    }
                }
            }
            Err(_) => {
                let _ = write_response(
                    stream,
                    "400 Bad Request",
                    "text/plain; charset=utf-8",
                    b"bad payload",
                );
            }
        },
        _ => {
            let _ = write_response(
                stream,
                "404 Not Found",
                "text/plain; charset=utf-8",
                b"not found",
            );
        }
    }
}

fn read_http_request(
    stream: &mut TcpStream,
) -> std::io::Result<(String, String, Option<String>, Vec<u8>)> {
    let mut raw = Vec::with_capacity(2048);
    let mut tmp = [0u8; 2048];
    let header_end = loop {
        if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos;
        }
        if raw.len() >= MAX_HEADER_BYTES {
            return Err(std::io::Error::new(
                ErrorKind::InvalidData,
                "header too large",
            ));
        }
        let n = stream.read(&mut tmp)?;
        if n == 0 {
            return Err(std::io::Error::new(ErrorKind::UnexpectedEof, "eof"));
        }
        raw.extend_from_slice(&tmp[..n]);
    };

    let head = String::from_utf8_lossy(&raw[..header_end]);
    let mut lines = head.split("\r\n");
    let first = lines.next().unwrap_or("");
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("").to_owned();
    let target = parts.next().unwrap_or("/").to_owned();

    let mut content_length = 0usize;
    let mut hdr_token = None;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim();
            let val = v.trim();
            if key.eq_ignore_ascii_case("content-length") {
                content_length = val.parse::<usize>().unwrap_or(0).min(MAX_BODY_BYTES);
            } else if key.eq_ignore_ascii_case("x-nanatype-token") {
                hdr_token = Some(val.to_owned());
            }
        }
    }

    let mut body = raw[header_end + 4..].to_vec();
    if body.len() > content_length {
        body.truncate(content_length);
    }
    while body.len() < content_length {
        let need = (content_length - body.len()).min(tmp.len());
        let n = stream.read(&mut tmp[..need])?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&tmp[..n]);
    }
    Ok((method, target, hdr_token, body))
}

fn split_target(target: &str) -> (&str, Option<&str>) {
    let Some((path, query)) = target.split_once('?') else {
        return (target, None);
    };
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=')
            && k == "token"
        {
            return (path, Some(v));
        }
    }
    (path, None)
}

fn write_response(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
) -> std::io::Result<()> {
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}

fn bcp47_for_web(language: &str) -> &str {
    let trimmed = language.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("auto") {
        ""
    } else if trimmed == "yue" {
        "zh-HK"
    } else {
        trimmed
    }
}

fn render_bridge_html(language: &str) -> String {
    let lang = bcp47_for_web(language);
    let primary = language.split('-').next().unwrap_or("en");
    let (title, warn, start_lbl, stop_lbl, waiting_lbl) = match primary {
        "zh" => (
            "NanaType 浏览器在线语音识别",
            "提示：浏览器内置在线语音识别依赖浏览器厂商的云端服务（例如 Google / Edge 服务），在部分网络环境下可能无法连接或报错（network）。若网络受阻，请切回本地离线模型。",
            "开始识别",
            "停止识别",
            "正在连接浏览器语音引擎…",
        ),
        "ja" => (
            "NanaType Web オンライン音声認識",
            "注意：ブラウザ内蔵の音声認識は各ベンダーのオンラインサービスに依存するため、一部ネットワーク環境では接続できない場合があります（network エラー時はローカルモデルをご利用ください）。",
            "認識を開始",
            "停止",
            "ブラウザの音声認識に接続中…",
        ),
        _ => (
            "NanaType Browser Online Speech",
            "Note: Browser built-in online ASR depends on vendor cloud speech servers (e.g., Google / Edge) and may fail or be blocked in restricted networks. Switch back to local models if blocked.",
            "Start listening",
            "Stop",
            "Connecting browser speech recognition…",
        ),
    };
    let lang_json = serde_json::to_string(lang).unwrap_or_else(|_| "\"\"".into());
    let start_json = serde_json::to_string(start_lbl).unwrap_or_default();
    let stop_json = serde_json::to_string(stop_lbl).unwrap_or_default();

    format!(
        r#"<!doctype html>
<html>
<head>
<meta charset="utf-8">
<title>{title}</title>
<style>
  :root {{ color-scheme: light dark; font-family: system-ui, -apple-system, sans-serif; }}
  body {{ max-width: 680px; margin: 40px auto; padding: 0 20px; line-height: 1.6; }}
  .warn {{ padding: 12px 16px; border-radius: 8px; background: #f59e0b22; border: 1px solid #f59e0b66; margin: 16px 0; font-size: 14px; }}
  .card {{ padding: 16px; border-radius: 10px; border: 1px solid #8884; margin-top: 16px; }}
  button {{ padding: 8px 16px; font-size: 14px; border-radius: 6px; border: 1px solid #8886; cursor: pointer; }}
  .status {{ font-weight: 600; margin-bottom: 8px; }}
  .transcript {{ min-height: 54px; white-space: pre-wrap; opacity: 0.9; }}
</style>
</head>
<body>
  <h2>{title}</h2>
  <div class="warn">{warn}</div>
  <div class="card">
    <div id="status" class="status">{waiting_lbl}</div>
    <div id="transcript" class="transcript"></div>
    <button id="toggle">{start_lbl}</button>
  </div>
<script>
const params = new URLSearchParams(location.search);
const token = params.get("token") || "";
const headers = {{ "Content-Type": "application/json", "X-NanaType-Token": token }};
const lang = {lang_json};
const startLbl = {start_json};
const stopLbl = {stop_json};
const SR = window.SpeechRecognition || window.webkitSpeechRecognition;
const statusEl = document.getElementById("status");
const transcriptEl = document.getElementById("transcript");
const toggleBtn = document.getElementById("toggle");

let active = true;
let userStopped = false;
let missed = 0;
let rec = null;

function stopFromDisconnect() {{
  active = false;
  userStopped = true;
  try {{ if (rec) rec.stop(); }} catch (_) {{}}
  statusEl.textContent = "Stopped";
  toggleBtn.textContent = startLbl;
  toggleBtn.disabled = true;
}}

async function postEvent(payload) {{
  try {{
    const res = await fetch("/event?token=" + encodeURIComponent(token), {{
      method: "POST", headers, body: JSON.stringify(payload)
    }});
    if (!res.ok) throw new Error("http");
    const data = await res.json();
    missed = 0;
    if (!data.active && active) stopFromDisconnect();
  }} catch (_) {{
    missed += 1;
    if (missed >= 2 && active) stopFromDisconnect();
  }}
}}

if (!SR) {{
  statusEl.textContent = "SpeechRecognition API unsupported in this browser (try Chrome or Edge).";
  toggleBtn.disabled = true;
  postEvent({{ type: "error", code: "unsupported" }});
}} else {{
  rec = new SR();
  rec.continuous = true;
  rec.interimResults = true;
  if (lang) rec.lang = lang;

  rec.onstart = () => {{
    statusEl.textContent = "Listening" + (lang ? " (" + lang + ")" : "");
    toggleBtn.textContent = stopLbl;
    postEvent({{ type: "ready" }});
  }};
  rec.onspeechstart = () => postEvent({{ type: "speech_start" }});
  rec.onspeechend = () => postEvent({{ type: "speech_end" }});
  rec.onresult = (ev) => {{
    let interim = "";
    for (let i = ev.resultIndex; i < ev.results.length; i++) {{
      const r = ev.results[i];
      const text = r[0] && r[0].transcript ? r[0].transcript : "";
      if (r.isFinal) {{
        transcriptEl.textContent = text;
        postEvent({{ type: "final", text }});
      }} else {{
        interim += text;
      }}
    }}
    if (interim) {{
      transcriptEl.textContent = interim;
      postEvent({{ type: "partial", text: interim }});
    }}
  }};
  rec.onerror = (ev) => {{
    const code = ev.error || "unknown";
    if (code === "no-speech" || code === "aborted") return;
    statusEl.textContent = "Error: " + code;
    if (code === "network" || code === "service-not-allowed" || code === "not-allowed" || code === "audio-capture" || code === "language-not-supported") {{
      active = false;
      toggleBtn.textContent = startLbl;
      postEvent({{ type: "error", code, message: ev.message || code }});
    }}
  }};
  rec.onend = () => {{
    if (active && !userStopped) {{
      postEvent({{ type: "session_end" }});
      setTimeout(() => {{ try {{ rec.start(); }} catch (_) {{}} }}, 250);
    }} else {{
      statusEl.textContent = "Stopped";
      toggleBtn.textContent = startLbl;
    }}
  }};

  toggleBtn.onclick = () => {{
    if (!userStopped && active) {{
      userStopped = true;
      active = false;
      toggleBtn.disabled = true;
      try {{ rec.stop(); }} catch (_) {{}}
      postEvent({{ type: "stop" }});
    }}
  }};

  try {{ rec.start(); }} catch (_) {{
    statusEl.textContent = startLbl;
  }}

  setInterval(async () => {{
    if (!active || userStopped) return;
    try {{
      const res = await fetch("/status?token=" + encodeURIComponent(token));
      if (!res.ok) throw new Error("status");
      const data = await res.json();
      missed = 0;
      if (!data.active && active) {{
        stopFromDisconnect();
      }}
    }} catch (_) {{
      missed += 1;
      if (missed >= 2 && active) {{
        stopFromDisconnect();
      }}
    }}
  }}, 1500);
}}
</script>
</body>
</html>
"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_state() -> (BridgeState, crossbeam_channel::Receiver<(u64, Event)>) {
        let (tx, rx) = crossbeam_channel::unbounded();
        let deliver: Deliver = Arc::new(move |g, ev| {
            let _ = tx.send((g, ev));
        });
        let style = SpeechStyleProfile {
            prefer_strip_trailing_period: Some(true),
            ..Default::default()
        };
        let state = BridgeState {
            generation: 7,
            style_settings: SpeechStyleConfig::default(),
            style: Arc::new(RwLock::new(style)),
            activity: Arc::new(Mutex::new(Activity::default())),
            deliver,
            next_id: 1,
            current_id: None,
            sent_ready: false,
        };
        (state, rx)
    }

    fn test_shared() -> (Arc<BridgeShared>, crossbeam_channel::Receiver<(u64, Event)>) {
        let (state, rx) = test_state();
        let shared = Arc::new(BridgeShared {
            token: "secret123".into(),
            html: render_bridge_html("zh-CN"),
            poller: Arc::new(Poller::new().unwrap()),
            cancel: Arc::new(AtomicBool::new(false)),
            state: Mutex::new(state),
            fatal: Mutex::new(None),
        });
        (shared, rx)
    }

    #[test]
    fn bridge_forwards_partial_final_with_style_and_maps_network_errors() {
        let (mut state, rx) = test_state();
        assert!(state.handle_event(WebEvent::Ready).unwrap());
        assert!(
            state
                .handle_event(WebEvent::Partial {
                    text: "你好".into()
                })
                .unwrap()
        );
        assert!(
            state
                .handle_event(WebEvent::Final {
                    text: "嗯，你好世界。".into()
                })
                .unwrap()
        );

        let events: Vec<Event> = rx.try_iter().map(|(_, e)| e).collect();
        assert!(matches!(events[0], Event::Ready(Backend::Web)));
        assert!(matches!(events[1], Event::Pending(1)));
        assert!(matches!(events[2], Event::Partial(1, ref t) if t == "你好"));
        assert!(matches!(events[3], Event::Final(1, ref t) if t == "你好世界"));

        let err = state
            .handle_event(WebEvent::Error {
                code: "network".into(),
                message: String::new(),
            })
            .unwrap_err();
        assert_eq!(err.key, "speech-web-network-blocked");
    }

    #[test]
    fn http_rejects_bad_token_and_serves_valid_token() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let (shared, _rx) = test_shared();

        let t = std::thread::spawn({
            let shared = Arc::clone(&shared);
            move || {
                for _ in 0..2 {
                    let (mut s, _) = listener.accept().unwrap();
                    handle_connection_shared(&mut s, &shared);
                }
            }
        });

        let mut bad = TcpStream::connect(addr).unwrap();
        bad.write_all(b"GET /?token=wrong HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .unwrap();
        let mut resp_bad = String::new();
        bad.read_to_string(&mut resp_bad).unwrap();
        assert!(resp_bad.starts_with("HTTP/1.1 403 Forbidden"));

        let mut good = TcpStream::connect(addr).unwrap();
        good.write_all(b"GET /?token=secret123 HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .unwrap();
        let mut resp_good = String::new();
        good.read_to_string(&mut resp_good).unwrap();
        assert!(resp_good.starts_with("HTTP/1.1 200 OK"));
        assert!(resp_good.contains("SpeechRecognition"));

        t.join().unwrap();
    }

    #[test]
    fn nonblocking_accept_wakes_immediately_on_poller_stop() {
        let cancel = Arc::new(AtomicBool::new(false));
        let activity = Arc::new(Mutex::new(Activity::default()));
        let wake_slot = Arc::new(Mutex::new(None));
        let style = Arc::new(RwLock::new(SpeechStyleProfile::default()));
        let (tx, rx) = crossbeam_channel::unbounded();
        let deliver: Deliver = Arc::new(move |g, ev| {
            let _ = tx.send((g, ev));
        });

        let t = std::thread::spawn({
            let cancel = Arc::clone(&cancel);
            let activity = Arc::clone(&activity);
            let wake_slot = Arc::clone(&wake_slot);
            move || {
                run(
                    "en-US",
                    SpeechStyleConfig::default(),
                    style,
                    1,
                    &cancel,
                    &activity,
                    &wake_slot,
                    &deliver,
                )
            }
        });

        let (_, ev) = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(matches!(ev, Event::WebBridge(_)));

        let started = Instant::now();
        cancel.store(true, Ordering::Release);
        let poller = wake_slot
            .lock()
            .unwrap()
            .as_ref()
            .cloned()
            .expect("wake poller registered");
        let _ = poller.notify();
        drop(poller);
        t.join().unwrap().unwrap();
        assert!(started.elapsed() < Duration::from_secs(1));
        assert!(wake_slot.lock().unwrap().is_none());
    }

    #[test]
    fn speech_start_without_transcript_and_session_end_never_leak_pending() {
        let (mut state, rx) = test_state();
        assert!(state.handle_event(WebEvent::SpeechStart).unwrap());
        {
            let a = state.activity.lock().unwrap();
            assert!(a.speaking);
            assert_eq!(a.pending, 0);
        }
        assert!(state.handle_event(WebEvent::SpeechEnd).unwrap());
        {
            let a = state.activity.lock().unwrap();
            assert!(!a.speaking);
            assert_eq!(a.pending, 0);
        }

        // Partial followed by browser session_end flushes an empty Final so pending returns to 0.
        assert!(
            state
                .handle_event(WebEvent::Partial {
                    text: "半截话".into()
                })
                .unwrap()
        );
        assert_eq!(state.activity.lock().unwrap().pending, 1);
        assert!(state.handle_event(WebEvent::SessionEnd).unwrap());
        {
            let a = state.activity.lock().unwrap();
            assert!(!a.speaking);
            assert_eq!(a.pending, 0);
        }
        let events: Vec<Event> = rx.try_iter().map(|(_, e)| e).collect();
        assert!(matches!(events.last(), Some(Event::Final(1, t)) if t.is_empty()));

        assert!(!state.handle_event(WebEvent::Stop).unwrap());

        let html = render_bridge_html("zh-CN");
        assert!(html.contains("onspeechstart"));
        assert!(html.contains("onspeechend"));
        assert!(html.contains("stopFromDisconnect"));
        assert!(html.contains("toggleBtn.disabled = true"));
        assert!(html.contains("session_end"));
    }

    #[test]
    fn rejects_excess_connections_with_503() {
        let cancel = Arc::new(AtomicBool::new(false));
        let activity = Arc::new(Mutex::new(Activity::default()));
        let wake_slot = Arc::new(Mutex::new(None));
        let style = Arc::new(RwLock::new(SpeechStyleProfile::default()));
        let (tx, rx) = crossbeam_channel::unbounded();
        let deliver: Deliver = Arc::new(move |g, ev| {
            let _ = tx.send((g, ev));
        });

        let t = std::thread::spawn({
            let cancel = Arc::clone(&cancel);
            let activity = Arc::clone(&activity);
            let wake_slot = Arc::clone(&wake_slot);
            move || {
                run(
                    "en-US",
                    SpeechStyleConfig::default(),
                    style,
                    1,
                    &cancel,
                    &activity,
                    &wake_slot,
                    &deliver,
                )
            }
        });

        let (_, Event::WebBridge(url)) = rx.recv_timeout(Duration::from_secs(2)).unwrap() else {
            panic!("expected WebBridge URL event");
        };
        let host_port = url
            .strip_prefix("http://")
            .and_then(|s| s.split('/').next())
            .expect("bridge URL host:port");
        let addr: std::net::SocketAddr = host_port.parse().expect("parse loopback bridge addr");

        let mut held = Vec::with_capacity(MAX_BRIDGE_CONNECTIONS);
        for _ in 0..MAX_BRIDGE_CONNECTIONS {
            held.push(TcpStream::connect(addr).unwrap());
        }
        // Give accept loop a moment to spawn all active handlers.
        std::thread::sleep(Duration::from_millis(50));

        let mut extra = TcpStream::connect(addr).unwrap();
        extra
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut resp = String::new();
        extra.read_to_string(&mut resp).unwrap();
        assert!(
            resp.starts_with("HTTP/1.1 503 Service Unavailable"),
            "expected 503, got: {resp:?}"
        );

        drop(held);
        cancel.store(true, Ordering::Release);
        if let Some(poller) = wake_slot.lock().unwrap().as_ref().cloned() {
            let _ = poller.notify();
        }
        t.join().unwrap().unwrap();
    }
}
