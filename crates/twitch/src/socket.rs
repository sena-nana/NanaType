//! One anonymous IRC connection to one channel.
use crate::{
    Event, Room,
    irc::{self, Incoming},
};
use nanatype_net::ws::{
    MaybeTlsStream, Message, StopSignal, WebSocket, WebSocketConfig, WsConnectOptions,
    maybe_tls_tcp, ws_connect, ws_idle,
};
use std::{
    net::TcpStream,
    time::{Duration, Instant},
};

type Socket = WebSocket<MaybeTlsStream<TcpStream>>;

const PING_EVERY: Duration = Duration::from_secs(60);
const SILENCE: Duration = Duration::from_secs(90);
const JOIN_DEADLINE: Duration = Duration::from_secs(15);

fn connect(endpoint: &str) -> Result<Socket, String> {
    let config = WebSocketConfig::default()
        .max_message_size(Some(1 << 20))
        .max_frame_size(Some(1 << 20));
    let opts = WsConnectOptions {
        connect_timeout: Duration::from_secs(3),
        handshake_timeout: Some(Duration::from_secs(5)),
        write_timeout: Some(Duration::from_secs(2)),
        config: Some(config),
        ..Default::default()
    };
    ws_connect(endpoint, &opts).map_err(|_| "transport-connect-failed".into())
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
            Err(error) if ws_idle(&error) => continue,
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
