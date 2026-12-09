//! Single-instance guard. The first instance listens on a loopback port
//! derived from the user's identity; a second launch connects, proves it is
//! the same user and app, asks it to come forward, and exits.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::OnceLock;
use std::thread;
use std::time::Duration;

const TAG: &str = "nanatype";
const PORT_BASE: u16 = 41_000;
const PORT_SPAN: u16 = 8_000;

fn port() -> u16 {
    PORT_BASE + (identity() % u64::from(PORT_SPAN)) as u16
}

fn hello() -> String {
    format!("{TAG}:show:{:016x}\n", identity())
}

fn ready() -> String {
    format!("{TAG}:ok\n")
}

enum Instance {
    /// We are the first; `listener` reports later launches.
    Primary(TcpListener),
    /// Another instance of this user is running and was told to show itself.
    Secondary,
}

static LISTENER: OnceLock<TcpListener> = OnceLock::new();

/// Become this user's instance of NanaType. `false` when one is already
/// running: it was told to come forward, and this launch should exit.
pub fn claim() -> bool {
    match acquire() {
        Instance::Primary(listener) => {
            LISTENER.set(listener).ok();
            true
        }
        Instance::Secondary => false,
    }
}

/// Answer later launches with `show`; call once the program can dispatch.
pub fn serve(show: impl Fn() + Send + 'static) {
    if let Some(listener) = LISTENER.get().and_then(|l| l.try_clone().ok()) {
        listen(listener, show);
    }
}

/// Who is launching: the account's home folder, which differs per user and
/// stays the same across that user's launches.
fn identity() -> u64 {
    let home =
        std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).unwrap_or_default();
    nanatype_model::codec::fnv1a64(home.to_string_lossy().as_bytes())
}

fn acquire() -> Instance {
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port()));
    match TcpListener::bind(addr) {
        Ok(listener) => Instance::Primary(listener),
        Err(_) if knock(&addr) => Instance::Secondary,
        // The port is taken by something that is not our instance; run anyway.
        Err(_) => match TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))) {
            Ok(l) => Instance::Primary(l),
            Err(_) => Instance::Secondary,
        },
    }
}

/// True when the listener at `addr` is this user's instance and agreed to show.
fn knock(addr: &SocketAddr) -> bool {
    let Ok(mut stream) = TcpStream::connect_timeout(addr, Duration::from_millis(500)) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
    if stream.write_all(hello().as_bytes()).is_err() {
        return false;
    }
    let ready = ready();
    let mut reply = vec![0u8; ready.len()];
    stream.read_exact(&mut reply).is_ok() && reply == ready.as_bytes()
}

/// Call `show` whenever another launch of this user knocks.
fn listen(listener: TcpListener, show: impl Fn() + Send + 'static) {
    let expected = hello();
    let ready = ready();
    thread::Builder::new()
        .name(format!("{TAG}-instance"))
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut stream = stream;
                let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
                let mut buf = [0u8; 64];
                if let Ok(n) = stream.read(&mut buf)
                    && buf[..n] == *expected.as_bytes()
                {
                    let _ = stream.write_all(ready.as_bytes());
                    show();
                }
            }
        })
        .expect("spawn instance listener");
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn a_foreign_listener_is_not_mistaken_for_an_instance() {
        let foreign = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let addr = foreign.local_addr().unwrap();
        thread::spawn(move || {
            for stream in foreign.incoming().flatten() {
                drop(stream);
            }
        });
        assert!(!knock(&addr));
    }

    #[test]
    fn the_same_user_is_shown() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, rx) = mpsc::channel();
        listen(listener, move || tx.send(()).unwrap());
        assert!(knock(&addr));
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
    }

    #[test]
    fn product_ports_do_not_overlap() {
        // Stay below the ephemeral range Windows and macOS hand out.
        assert!(u32::from(PORT_BASE) + u32::from(PORT_SPAN) <= 49_152);
    }
}
