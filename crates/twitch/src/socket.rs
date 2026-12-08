//! One anonymous IRC connection to one channel.
use crate::{
    Event, Room,
    irc::{self, Incoming},
};
use nanatype_model::{StopSignal, maybe_tls_tcp, tcp_connect_timeout};
use std::{
    net::TcpStream,
    time::{Duration, Instant},
};
use tungstenite::{Message, WebSocket, client::IntoClientRequest, stream::MaybeTlsStream};

type Socket = WebSocket<MaybeTlsStream<TcpStream>>;

const PING_EVERY: Duration = Duration::from_secs(60);
const SILENCE: Duration = Duration::from_secs(90);
const JOIN_DEADLINE: Duration = Duration::from_secs(15);

fn connect(endpoint: &str) -> Result<Socket, String> {
    let request = endpoint
        .into_client_request()
        .map_err(|_| "invalid-endpoint")?;
    let host = request
        .uri()
        .host()
        .ok_or("invalid-endpoint")?
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_owned();
    let port = request
        .uri()
        .port_u16()
        .unwrap_or(if request.uri().scheme_str() == Some("wss") {
            443
        } else {
            80
        });
    let stream = tcp_connect_timeout(&host, port, Duration::from_secs(3))
        .map_err(|_| "transport-connect-failed")?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let config = tungstenite::protocol::WebSocketConfig::default()
        .max_message_size(Some(1 << 20))
        .max_frame_size(Some(1 << 20));
    let (socket, _) = tungstenite::client_tls_with_config(request, stream, Some(config), None)
        .map_err(|_| "transport-connect-failed")?;
    if let Some(tcp) = maybe_tls_tcp(socket.get_ref()) {
        let _ = tcp.set_write_timeout(Some(Duration::from_secs(2)));
    }
    Ok(socket)
}

fn say(socket: &mut Socket, line: &str) -> Result<(), String> {
    socket
        .send(Message::text(line))
        .map_err(|_| "disconnected".into())
}

/// Join `channel` and deliver its chat until the connection ends. `Ok` means
/// Twitch asked us to reconnect (or the connection was cancelled).
pub(crate) fn run(
    endpoint: &str,
    channel: &str,
    cancel: &StopSignal,
    joined: &mut dyn FnMut(Room),
    emit: &dyn Fn(Event),
) -> Result<(), String> {
    if cancel.is_stopped() {
        return Ok(());
    }
    let mut socket = connect(endpoint)?;
    let _socket_guard =
        cancel.attach(maybe_tls_tcp(socket.get_ref()).and_then(|s| s.try_clone().ok()));
    if cancel.is_stopped() {
        return Ok(());
    }
    say(&mut socket, "CAP REQ :twitch.tv/tags twitch.tv/commands")?;
    say(&mut socket, &format!("NICK {}", irc::anonymous_nick()))?;
    say(&mut socket, &format!("JOIN #{channel}"))?;
    let started = Instant::now();
    let mut heard = Instant::now();
    let mut pinged = Instant::now();
    let mut room = false;
    while !cancel.is_stopped() {
        if pinged.elapsed() >= PING_EVERY {
            say(&mut socket, "PING :nanatype")?;
            pinged = Instant::now();
        }
        if heard.elapsed() >= SILENCE {
            return Err("heartbeat-timeout".into());
        }
        if !room && started.elapsed() >= JOIN_DEADLINE {
            return Err("channel-unavailable".into());
        }
        let next_deadline = (pinged + PING_EVERY).min(heard + SILENCE);
        let next_deadline = if room {
            next_deadline
        } else {
            next_deadline.min(started + JOIN_DEADLINE)
        };
        let wait = next_deadline
            .saturating_duration_since(Instant::now())
            .max(Duration::from_millis(1));
        if let Some(tcp) = maybe_tls_tcp(socket.get_ref()) {
            let _ = tcp.set_read_timeout(Some(wait));
        }
        let text = match socket.read() {
            Ok(Message::Text(text)) => text,
            Ok(Message::Close(_)) => {
                return if cancel.is_stopped() {
                    Ok(())
                } else {
                    Err("disconnected".into())
                };
            }
            Ok(_) => continue,
            Err(error) if nanatype_model::ws_idle(&error) => continue,
            Err(_) => {
                return if cancel.is_stopped() {
                    Ok(())
                } else {
                    Err("disconnected".into())
                };
            }
        };
        heard = Instant::now();
        for raw in text.split("\r\n").filter(|l| !l.is_empty()) {
            let Some(line) = irc::parse(raw) else {
                continue;
            };
            match irc::interpret(&line, channel) {
                Incoming::Ping(token) => say(&mut socket, &format!("PONG :{token}"))?,
                Incoming::Reconnect => return Ok(()),
                Incoming::Joined(r) => {
                    room = true;
                    joined(r);
                }
                Incoming::Event(event) if room => emit(event),
                Incoming::Refused(code) => return Err(code),
                _ => {}
            }
        }
    }
    let _ = socket.close(None);
    Ok(())
}
