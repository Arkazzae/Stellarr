//! What the tests share: folders that go away again, and a server of
//! releases that misbehaves as it is told.

use std::{
    fs,
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering},
    },
    thread,
    time::Duration,
};

/// A folder of a test's own.
pub struct Folder(PathBuf);

impl Folder {
    pub fn new() -> Folder {
        static MADE: AtomicU32 = AtomicU32::new(0);
        let number = MADE.fetch_add(1, Ordering::Relaxed);
        let name = format!("stellarr-updater-{}-{number}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        fs::create_dir_all(&folder).unwrap();
        // macOS names its temporary folder by a link.
        #[cfg(unix)]
        let folder = folder.canonicalize().unwrap();
        Folder(folder)
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// What the server does with a question.
pub enum Reply {
    Status(u16),
    Whole(Vec<u8>),
    /// The file from that byte on.
    Rest(Vec<u8>, usize),
    /// Announces the whole file and hangs up after so many bytes.
    Cut(Vec<u8>, usize),
    /// Announces the whole file and falls silent after so many bytes.
    Stall(Vec<u8>, usize),
}

pub struct Server {
    pub address: String,
    asked: Arc<Mutex<Vec<String>>>,
}

impl Server {
    /// `reply` gets the path and the byte the file is asked for from.
    pub fn new(reply: impl Fn(&str, usize) -> Reply + Send + Sync + 'static) -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(vec![]));
        let (seen, reply) = (asked.clone(), Arc::new(reply));
        // It ends with the tests' process.
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (seen, reply) = (seen.clone(), reply.clone());
                thread::spawn(move || answer(stream, &seen, &*reply));
            }
        });
        Server { address, asked }
    }

    /// The questions so far, head and all.
    pub fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
}

fn answer(stream: TcpStream, seen: &Mutex<Vec<String>>, reply: &dyn Fn(&str, usize) -> Reply) {
    let mut lines = BufReader::new(&stream).lines();
    let mut head = String::new();
    while let Some(Ok(line)) = lines.next() {
        if line.is_empty() {
            break;
        }
        head += &(line + "\n");
    }
    let Some(path) = head.split(' ').nth(1) else {
        return;
    };
    seen.lock().unwrap().push(head.clone());
    let from = head.lines().find_map(|line| {
        let range = line.to_lowercase();
        let from = range.strip_prefix("range: bytes=")?.strip_suffix('-')?;
        from.parse().ok()
    });
    let mut out = &stream;
    let mut say = |status: u16, size: usize, more: &str, bytes: &[u8]| {
        let head = format!(
            "HTTP/1.1 {status} Said\r\nContent-Length: {size}\r\nConnection: close\r\n{more}\r\n"
        );
        // The other side may have hung up; that is its test's matter.
        let _ = out.write_all(head.as_bytes());
        let _ = out.write_all(bytes);
        let _ = out.flush();
    };
    match reply(path, from.unwrap_or(0)) {
        Reply::Status(status) => say(status, 0, "", &[]),
        Reply::Whole(bytes) => say(200, bytes.len(), "", &bytes),
        Reply::Cut(bytes, at) => say(200, bytes.len(), "", &bytes[..at]),
        Reply::Rest(bytes, from) => {
            let all = bytes.len();
            let range = format!("Content-Range: bytes {from}-{}/{all}\r\n", all - 1);
            say(206, all - from, &range, &bytes[from..])
        }
        Reply::Stall(bytes, at) => {
            say(200, bytes.len(), "", &bytes[..at]);
            thread::sleep(Duration::from_secs(20));
        }
    }
}
