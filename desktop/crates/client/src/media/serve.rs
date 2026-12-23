//! A stand-in for the server's file route: it gives a file or parts of it at
//! a line's own pace, and breaks off when a test wants it to.
use super::{Source, fetch};
use crate::{chat_ops::Attachment, http::Api};
use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

/// What the line and the server are like.
#[derive(Clone, Copy)]
pub(crate) struct Line {
    /// Whether the server gives parts of files.
    pub parts: bool,
    /// Bytes a second, or nothing for as many as go.
    pub rate: Option<u64>,
    /// From a request to the first byte of its answer.
    pub wait: Duration,
}
pub(crate) const FAST: Line = Line {
    parts: true,
    rate: None,
    wait: Duration::ZERO,
};

struct Shared {
    body: Vec<u8>,
    line: Line,
    /// Where each answer began.
    asked: Mutex<Vec<u64>>,
    sent: AtomicU64,
    /// The next answer breaks off after this many bytes.
    breaks: Mutex<Option<u64>>,
    /// Nobody answers.
    down: AtomicBool,
    /// The size it says in place of the file's own.
    says: Mutex<Option<u64>>,
}
pub(crate) struct Served {
    shared: Arc<Shared>,
    api: Api,
    tasks: tokio::runtime::Handle,
    /// Ends the session, and with it whatever still fetches.
    end: Option<tokio::sync::oneshot::Sender<()>>,
}
impl Served {
    pub fn new(body: Vec<u8>, line: Line) -> Self {
        let shared = Arc::new(Shared {
            body,
            line,
            asked: Mutex::default(),
            sent: AtomicU64::new(0),
            breaks: Mutex::default(),
            down: AtomicBool::new(false),
            says: Mutex::default(),
        });
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let answers = shared.clone();
        thread::spawn(move || {
            for stream in listener.incoming().map_while(Result::ok) {
                let answers = answers.clone();
                thread::spawn(move || answers.answer(stream));
            }
        });
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let tasks = runtime.handle().clone();
        let (end, ended) = tokio::sync::oneshot::channel();
        thread::spawn(move || {
            let _ = runtime.block_on(ended);
        });
        let api = Api {
            origin,
            cookie: "session=stand-in".parse().unwrap(),
            server: "srv".into(),
            client: reqwest::Client::builder()
                .timeout(Duration::from_secs(10))
                .build()
                .unwrap(),
        };
        Self {
            shared,
            api,
            tasks,
            end: Some(end),
        }
    }
    /// Asks for the file as a press of play does.
    pub fn press(&self, content_type: &str) -> Result<Source, &'static str> {
        let file = Attachment {
            id: "0f0e-20".into(),
            name: "clip".into(),
            size: self.shared.body.len() as u64,
            content_type: content_type.into(),
            ..Default::default()
        };
        let (api, (tx, rx)) = (self.api.clone(), mpsc::channel());
        self.tasks.spawn(async move {
            let _ = tx.send(fetch::fetch(&api, &file).await);
        });
        rx.recv_timeout(Duration::from_secs(20)).unwrap()
    }
    pub fn asked(&self) -> Vec<u64> {
        self.shared.asked.lock().unwrap().clone()
    }
    pub fn sent(&self) -> u64 {
        self.shared.sent.load(Ordering::Relaxed)
    }
    pub fn breaks_after(&self, bytes: u64) {
        *self.shared.breaks.lock().unwrap() = Some(bytes);
    }
    pub fn down(&self, down: bool) {
        self.shared.down.store(down, Ordering::Relaxed);
    }
    pub fn says(&self, size: u64) {
        *self.shared.says.lock().unwrap() = Some(size);
    }
    pub fn ends_the_session(&mut self) {
        self.end = None;
    }
}
impl Shared {
    fn answer(&self, stream: TcpStream) {
        let mut reader = BufReader::new(stream);
        let mut head = String::new();
        while !head.ends_with("\r\n\r\n") {
            if reader.read_line(&mut head).unwrap_or(0) == 0 {
                return;
            }
        }
        if self.down.load(Ordering::Relaxed) {
            return;
        }
        let head = head.to_lowercase();
        let from = head
            .lines()
            .find_map(|line| line.strip_prefix("range: bytes="))
            .and_then(|range| range.strip_suffix('-')?.parse::<usize>().ok())
            .filter(|_| self.line.parts);
        let start = from.unwrap_or(0);
        self.asked.lock().unwrap().push(start as u64);
        let breaks = self.breaks.lock().unwrap().take();
        thread::sleep(self.line.wait);
        let mut out = reader.into_inner();
        let size = self.body.len();
        let says = self.says.lock().unwrap().unwrap_or(size as u64);
        let part = format!("Content-Range: bytes {start}-{}/{says}\r\n", size - 1);
        let (code, part) = match from {
            Some(_) => ("206 Partial Content", part.as_str()),
            None => ("200 OK", ""),
        };
        let _ = write!(
            out,
            "HTTP/1.1 {code}\r\nContent-Length: {}\r\n{part}Connection: close\r\n\r\n",
            size - start
        );
        let left = &self.body[start..];
        let left = &left[..left.len().min(breaks.unwrap_or(u64::MAX) as usize)];
        // Fifty pieces a second at a pace, each when it is due.
        let piece = self.line.rate.map_or(1 << 16, |rate| (rate / 50).max(1));
        let started = Instant::now();
        let mut sent = 0;
        for piece in left.chunks(piece as usize) {
            if let Some(rate) = self.line.rate {
                let due = Duration::from_secs_f64(sent as f64 / rate as f64);
                thread::sleep(due.saturating_sub(started.elapsed()));
            }
            if self.down.load(Ordering::Relaxed) || out.write_all(piece).is_err() {
                return;
            }
            sent += piece.len();
            self.sent.fetch_add(piece.len() as u64, Ordering::Relaxed);
        }
    }
}

/// Waits until `done`, and fails when that takes too long.
#[track_caller]
pub(crate) fn until(what: &str, mut done: impl FnMut() -> bool) {
    let started = Instant::now();
    while !done() {
        assert!(started.elapsed() < Duration::from_secs(20), "{what}");
        thread::sleep(Duration::from_millis(2));
    }
}
