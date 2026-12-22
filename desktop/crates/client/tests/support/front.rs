//! A front door for the API, as a proxy would stand there: every request goes
//! through it, and the next answers to `GET /api/bootstrap` can be held back,
//! refused or lost. It can also stand for the proxy with the certificate,
//! which activities ask for, and cut the hub off.
use super::*;
use std::{
    collections::VecDeque,
    io::{Read, Write},
    net::{Shutdown, TcpListener, TcpStream},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

/// The address people open, as the secure front tells the API.
const HOST: &str = "chat.test";

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Act {
    /// The request goes on this much later.
    Slow(Duration),
    /// The front answers for a server that is not up.
    Status(&'static str),
    /// The connection closes with no answer.
    Lose,
}
#[derive(Default)]
struct Ways {
    acts: Mutex<VecDeque<Act>>,
    /// Whether the API hears of `https://chat.test` and not of this address.
    secure: bool,
    hubs: Mutex<Vec<TcpStream>>,
    /// Nobody gets through for now.
    shut: AtomicBool,
}
pub(super) struct Front {
    pub origin: String,
    ways: Arc<Ways>,
    /// One word for every bootstrap that arrives.
    asked: mpsc::Receiver<()>,
}
impl Front {
    /// Stands in front of the API at `api`, a loopback address.
    pub fn new(api: &str) -> Self {
        Self::before(api, Ways::default())
    }
    /// The same as the proxy that has the certificate.
    pub fn secure(api: &str) -> Self {
        let secure = true;
        Self::before(
            api,
            Ways {
                secure,
                ..Ways::default()
            },
        )
    }
    fn before(api: &str, ways: Ways) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let ways = Arc::new(ways);
        let (tx, asked) = mpsc::channel();
        let (next, api) = (ways.clone(), api.to_owned());
        std::thread::spawn(move || {
            for stream in listener.incoming().map_while(Result::ok) {
                let (next, api, tx) = (next.clone(), api.clone(), tx.clone());
                std::thread::spawn(move || pass(stream, &api, &next, &tx));
            }
        });
        Self {
            origin,
            ways,
            asked,
        }
    }
    pub fn next(&self, acts: &[Act]) {
        self.ways.acts.lock().unwrap().extend(acts);
    }
    /// Ends every hub connection and lets nothing through until `open`.
    pub fn cut(&self) {
        self.ways.shut.store(true, Ordering::SeqCst);
        for hub in self.ways.hubs.lock().unwrap().drain(..) {
            let _ = hub.shutdown(Shutdown::Both);
        }
    }
    pub fn open(&self) {
        self.ways.shut.store(false, Ordering::SeqCst);
    }
    /// Waits for the next bootstrap that nobody waited for yet.
    pub fn asked(&self) {
        self.asked.recv_timeout(Duration::from_secs(20)).unwrap();
    }
    pub fn forget(&self) {
        while self.asked.try_recv().is_ok() {}
    }
}

/// Carries one request, or one hub connection, to the API and back.
fn pass(mut from: TcpStream, api: &str, ways: &Ways, asked: &mpsc::Sender<()>) -> Option<()> {
    let mut head = Vec::new();
    let mut byte = [0];
    while !head.ends_with(b"\r\n\r\n") {
        from.read_exact(&mut byte).ok()?;
        head.push(byte[0]);
    }
    let mut head = String::from_utf8(head).ok()?;
    if ways.shut.load(Ordering::SeqCst) {
        return None;
    }
    let mut refused = None;
    if head.starts_with("GET /api/bootstrap ") {
        let act = ways.acts.lock().unwrap().pop_front();
        let _ = asked.send(());
        match act {
            Some(Act::Lose) => return None,
            Some(Act::Slow(time)) => std::thread::sleep(time),
            Some(Act::Status(status)) => refused = Some(status),
            None => {}
        }
    }
    if let Some(status) = refused {
        let answer = format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        return from.write_all(answer.as_bytes()).ok();
    }
    if ways.secure {
        head = as_secure(&head);
    }
    let mut to = TcpStream::connect(api).ok()?;
    if head.to_ascii_lowercase().contains("\r\nupgrade: websocket") {
        ways.hubs.lock().unwrap().push(from.try_clone().ok()?);
    } else {
        // One request a connection, so that each is seen here.
        head.insert_str(head.len() - 2, "Connection: close\r\n");
    }
    to.write_all(head.as_bytes()).ok()?;
    let (mut up, mut down) = (from.try_clone().ok()?, to.try_clone().ok()?);
    let sent = std::thread::spawn(move || {
        let _ = std::io::copy(&mut up, &mut to);
        let _ = to.shutdown(Shutdown::Both);
    });
    let _ = std::io::copy(&mut down, &mut from);
    let _ = from.shutdown(Shutdown::Both);
    sent.join().ok()
}

/// A request's head as the proxy with the certificate passes it on.
fn as_secure(head: &str) -> String {
    let own = |line: &str| {
        let name = line.split(':').next().unwrap_or_default();
        ["host", "origin"]
            .iter()
            .any(|own| name.eq_ignore_ascii_case(own))
    };
    let mut lines: Vec<_> = head.trim_end().split("\r\n").filter(|l| !own(l)).collect();
    let (host, origin) = (format!("Host: {HOST}"), format!("Origin: https://{HOST}"));
    let whom = format!("X-Forwarded-Host: {HOST}");
    lines.extend([&*host, &*origin, &*whom, "X-Forwarded-Proto: https"]);
    lines.join("\r\n") + "\r\n\r\n"
}
