//! Anonymous Twitch IRC reader thread driven by [`PolledWsRunner`] with
//! cancellation-aware backoff and 0 Hz idle polling.
use super::{Room, SessionEvent, socket::TwitchIrcHandler};
use nanatype_net::{
    ReconnectLoop, StopSignal,
    ws::{PolledWsRunner, WsPoller, WsWaker},
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    thread,
    time::Duration,
};

pub(crate) type Deliver = Arc<dyn Fn(SessionEvent) + Send + Sync>;

pub(crate) struct ReaderHandle {
    cancel: Arc<StopSignal>,
    waker: WsWaker,
}

impl Drop for ReaderHandle {
    fn drop(&mut self) {
        self.cancel.cancel();
        self.waker.wake();
    }
}

pub(crate) fn spawn(
    endpoint: String,
    channel: String,
    epoch: Arc<AtomicU64>,
    deliver: Deliver,
    on_room: impl Fn(Room) + Send + 'static,
) -> Result<ReaderHandle, ()> {
    let poller = WsPoller::new().map_err(|_| ())?;
    let waker = poller.waker();
    let cancel = StopSignal::new();
    let worker_cancel = Arc::clone(&cancel);
    let spawn_epoch = epoch.load(Ordering::Acquire);
    thread::Builder::new()
        .name("nanatype-twitch-chat".into())
        .spawn(move || {
            run_with_poller(
                endpoint,
                channel,
                worker_cancel,
                poller,
                spawn_epoch,
                deliver,
                Box::new(on_room),
            );
        })
        .map_err(|_| ())?;
    Ok(ReaderHandle { cancel, waker })
}

#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn receive(
    endpoint: &str,
    channel: &str,
    cancel: Arc<StopSignal>,
    epoch: &AtomicU64,
    deliver: Deliver,
    on_room: impl Fn(Room) + Send + 'static,
) {
    let poller = WsPoller::new().expect("create Twitch reader poller");
    let spawn_epoch = epoch.load(Ordering::Acquire);
    run_with_poller(
        endpoint.to_owned(),
        channel.to_owned(),
        cancel,
        poller,
        spawn_epoch,
        deliver,
        Box::new(on_room),
    );
}

fn run_with_poller(
    endpoint: String,
    channel: String,
    cancel: Arc<StopSignal>,
    poller: WsPoller,
    spawn_epoch: u64,
    deliver: Deliver,
    on_room: Box<dyn Fn(Room) + Send>,
) {
    let emit = Box::new(move |event| {
        deliver(SessionEvent {
            epoch: spawn_epoch,
            event,
        });
    });
    let mut runner = PolledWsRunner::new(
        cancel,
        poller,
        ReconnectLoop::new(Duration::from_secs(1), Duration::from_secs(30)),
    );
    let mut handler = TwitchIrcHandler::new(endpoint, channel, on_room, emit);
    runner.run(&mut handler);
}

#[cfg(test)]
mod tests {
    use super::super::{ConnectionState, Event};
    use super::*;
    use crossbeam_channel::unbounded;
    use nanatype_net::ws::tungstenite::{self, Message};
    use std::net::TcpListener;
    use std::sync::Mutex;

    #[test]
    fn the_chat_joins_anonymously_and_delivers_after_roomstate() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut ws = tungstenite::accept(stream).unwrap();
            let mut said = Vec::new();
            while said.len() < 3 {
                if let Message::Text(text) = ws.read().unwrap() {
                    said.push(text.to_string());
                }
            }
            // Before the join is confirmed, chat is not ours yet.
            ws.send(Message::text(
                "@id=early;user-id=1 :a!a@a PRIVMSG #nana :early\r\n",
            ))
            .unwrap();
            ws.send(Message::text(
                ":tmi.twitch.tv CAP * ACK :twitch.tv/tags\r\n@room-id=1337 :tmi.twitch.tv ROOMSTATE #nana\r\nPING :tmi.twitch.tv\r\n",
            ))
            .unwrap();
            ws.send(Message::text(
                "@id=m1;user-id=2;display-name=B :b!b@b PRIVMSG #nana :hello\r\n",
            ))
            .unwrap();
            loop {
                match ws.read() {
                    Ok(Message::Text(text)) => said.push(text.to_string()),
                    Ok(_) => {}
                    Err(_) => break,
                }
                if said.iter().any(|s| s.starts_with("PONG")) {
                    break;
                }
            }
            said
        });
        let (tx, rx) = unbounded();
        let epoch = Arc::new(AtomicU64::new(7));
        let joined_room = Arc::new(Mutex::new(None));
        let cancel = StopSignal::new();
        let receiver = thread::spawn({
            let cancel = Arc::clone(&cancel);
            let epoch = Arc::clone(&epoch);
            let joined_room = Arc::clone(&joined_room);
            let deliver: Deliver = Arc::new(move |e| {
                let _ = tx.send(e);
            });
            move || {
                receive(
                    &format!("ws://{address}"),
                    "nana",
                    cancel,
                    &epoch,
                    deliver,
                    move |room| {
                        *joined_room.lock().unwrap() = Some(room);
                    },
                )
            }
        });
        let mut seen = Vec::new();
        while let Ok(event) = rx.recv_timeout(Duration::from_secs(5)) {
            assert_eq!(event.epoch, 7);
            seen.push(event.event.clone());
            if matches!(event.event, Event::Chat { .. }) {
                break;
            }
        }
        let said = server.join().unwrap();
        cancel.cancel();
        receiver.join().unwrap();
        assert_eq!(said[0], "CAP REQ :twitch.tv/tags twitch.tv/commands");
        assert!(said[1].starts_with("NICK justinfan"));
        assert_eq!(said[2], "JOIN #nana");
        assert!(said.contains(&"PONG :tmi.twitch.tv".to_owned()));
        let room = Room {
            login: "nana".into(),
            id: "1337".into(),
        };
        assert_eq!(seen[0], Event::Connection(ConnectionState::Connecting));
        assert_eq!(
            seen[1],
            Event::Connection(ConnectionState::Connected(room.clone()))
        );
        let Event::Chat { event, .. } = &seen[2] else {
            panic!("{seen:?}");
        };
        assert_eq!(event.id, "m1");
        assert_eq!(*joined_room.lock().unwrap(), Some(room));
    }

    #[test]
    fn worker_events_keep_spawn_epoch_after_channel_switch() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let (allow_chat_tx, allow_chat_rx) = unbounded();
        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut ws = tungstenite::accept(stream).unwrap();
            let mut said = 0;
            while said < 3 {
                if let Message::Text(_) = ws.read().unwrap() {
                    said += 1;
                }
            }
            ws.send(Message::text(
                ":tmi.twitch.tv CAP * ACK :twitch.tv/tags\r\n@room-id=1337 :tmi.twitch.tv ROOMSTATE #nana\r\n",
            ))
            .unwrap();
            allow_chat_rx.recv_timeout(Duration::from_secs(5)).unwrap();
            ws.send(Message::text(
                "@id=late;user-id=2;display-name=B :b!b@b PRIVMSG #nana :stale\r\n",
            ))
            .unwrap();
            let _ = ws.close(None);
        });
        let (tx, rx) = unbounded();
        let epoch = Arc::new(AtomicU64::new(7));
        let epoch_for_room = Arc::clone(&epoch);
        let handle = spawn(
            format!("ws://{address}"),
            "nana".into(),
            Arc::clone(&epoch),
            Arc::new(move |e| {
                let _ = tx.send(e);
            }),
            move |_| {
                // Simulate an immediate channel switch / epoch bump while this worker is running.
                epoch_for_room.store(8, Ordering::Release);
                let _ = allow_chat_tx.send(());
            },
        )
        .unwrap();
        let mut saw_chat = false;
        while let Ok(event) = rx.recv_timeout(Duration::from_secs(5)) {
            assert_eq!(
                event.epoch, 7,
                "events from prior worker must stay on spawn epoch 7, got {:?}",
                event.event
            );
            if matches!(event.event, Event::Chat { .. }) {
                saw_chat = true;
                break;
            }
        }
        assert!(saw_chat);
        drop(handle);
        server.join().unwrap();
    }
}
