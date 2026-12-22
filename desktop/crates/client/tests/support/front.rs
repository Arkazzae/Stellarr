//! A front door for the API, as a proxy would stand there: every request goes
//! through it, and the next answers to `GET /api/bootstrap` can be held back,
//! refused or lost.
use super::*;
use std::{
    collections::VecDeque,
    io::{Read, Write},
    net::{Shutdown, TcpListener, TcpStream},
    sync::Mutex,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Act {
    /// The request goes on this much later.
    Slow(Duration),
    /// The front answers for a server that is not up.
    Status(&'static str),
    /// The connection closes with no answer.
    Lose,
}
pub(super) struct Front {
    pub origin: String,
    acts: Arc<Mutex<VecDeque<Act>>>,
    /// One word for every bootstrap that arrives.
    asked: mpsc::Receiver<()>,
}
impl Front {
    /// Stands in front of the API at `api`, a loopback address.
    pub fn new(api: &str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let acts = Arc::<Mutex<VecDeque<Act>>>::default();
        let (tx, asked) = mpsc::channel();
        let (next, api) = (acts.clone(), api.to_owned());
        std::thread::spawn(move || {
            for stream in listener.incoming().map_while(Result::ok) {
                let (next, api, tx) = (next.clone(), api.clone(), tx.clone());
                std::thread::spawn(move || pass(stream, &api, &next, &tx));
            }
        });
        Self {
            origin,
            acts,
            asked,
        }
    }
    pub fn next(&self, acts: &[Act]) {
        self.acts.lock().unwrap().extend(acts);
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
fn pass(
    mut from: TcpStream,
    api: &str,
    acts: &Mutex<VecDeque<Act>>,
    asked: &mpsc::Sender<()>,
) -> Option<()> {
    let mut head = Vec::new();
    let mut byte = [0];
    while !head.ends_with(b"\r\n\r\n") {
        from.read_exact(&mut byte).ok()?;
        head.push(byte[0]);
    }
    let mut head = String::from_utf8(head).ok()?;
    let mut refused = None;
    if head.starts_with("GET /api/bootstrap ") {
        let act = acts.lock().unwrap().pop_front();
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
    let mut to = TcpStream::connect(api).ok()?;
    if !head.to_ascii_lowercase().contains("\r\nupgrade: websocket") {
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
