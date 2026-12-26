//! A bot worker for a test to be: it opens `/hubs/bots` over TCP with a token
//! and the subprotocol, reads `ready` and where it may post, sends and receives frames, and sees how
//! the connection closed. Without a token it sees how an upgrade was refused.
//!
//! ```ignore
//! let mut bot = BotClient::connect(server.address(), &token).await;   // ready read
//! bot.send(&json!({"type": "pong"})).await;
//! let frame = bot.frame().await;                                      // pings are answered, not shown
//! assert_eq!(bot.close().await, (4001, "superseded".to_string()));
//!
//! let refused = BotClient::refused(server.address(), Some("Bearer nope")).await;
//! assert_eq!(refused.status, 401);
//!
//! let mut sound = BotClient::sound(server.address(), &ticket).await;  // `/hubs/bots/voice`
//! sound.send_binary(&packets).await;
//! ```

use std::collections::VecDeque;
use std::net::SocketAddr;
use std::time::Duration;

use serde_json::{Value, json};
use stellarr_websocket::frame::{OP_BINARY, OP_CLOSE, OP_PING, OP_PONG, OP_TEXT, encode_frame};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::timeout;

/// How long a test waits for the server before it calls it silent.
const PATIENCE: Duration = Duration::from_secs(10);

pub const SUBPROTOCOL: &str = "stellarr.bot.v1";
/// The path and the subprotocol of the connection a bot's sound goes over.
pub const SOUND: (&str, &str) = ("/hubs/bots/voice", "stellarr.bot.voice.v1");

/// The answer to an upgrade request that was not an upgrade.
#[derive(Debug)]
pub struct Refused {
    pub status: u16,
    /// Header names in lower case.
    pub headers: Vec<(String, String)>,
    pub head: String,
}

impl Refused {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(have, _)| have == name)
            .map(|(_, value)| value.as_str())
    }
}

/// How the socket ended: the code and the reason of the close frame.
pub type Closed = (u16, String);

pub struct BotClient {
    stream: TcpStream,
    ready: Value,
    destinations: Vec<Value>,
    records: VecDeque<Value>,
    answer_pings: bool,
    pings: usize,
    closed: Option<Closed>,
}

/// What a read of the socket found.
enum Read {
    Text(String),
    Binary,
    Close(Option<Closed>),
    /// A protocol ping or pong.
    Control,
    Silent,
    /// The socket ended without a close frame.
    Gone,
}

/// Sends an upgrade request to `/hubs/bots` with exactly `headers` (beside the
/// ones that make it an upgrade) and reads the head of the answer. The stream
/// is the connection, upgraded when the status is 101.
pub async fn upgrade(address: SocketAddr, headers: &[(&str, &str)]) -> (Refused, TcpStream) {
    upgrade_at(address, "/hubs/bots", headers).await
}

/// [`upgrade`] at another path.
pub async fn upgrade_at(
    address: SocketAddr,
    path: &str,
    headers: &[(&str, &str)],
) -> (Refused, TcpStream) {
    let mut stream = TcpStream::connect(address)
        .await
        .expect("the server listens");
    let mut request = format!(
        "GET {path} HTTP/1.1\r\nHost: {address}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n"
    );
    for (name, value) in headers {
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    request.push_str("\r\n");
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        let byte = timeout(PATIENCE, stream.read_u8())
            .await
            .expect("the server answers")
            .expect("the server answers");
        head.push(byte);
    }
    let head = String::from_utf8(head).unwrap();
    let status = head.split(' ').nth(1).unwrap().parse().unwrap();
    let headers = head
        .lines()
        .skip(1)
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_string()))
        .collect();
    (
        Refused {
            status,
            headers,
            head,
        },
        stream,
    )
}

impl BotClient {
    /// Connects as a worker with `token`, and reads `ready`.
    pub async fn connect(address: SocketAddr, token: &str) -> BotClient {
        let (answer, stream) = upgrade(
            address,
            &[
                ("Authorization", &format!("Bearer {token}")),
                ("Sec-WebSocket-Protocol", SUBPROTOCOL),
            ],
        )
        .await;
        BotClient::from_upgrade(answer, stream).await
    }

    /// Takes an upgraded connection that is expected to say `ready`, and then
    /// where the bot may post.
    pub async fn from_upgrade(answer: Refused, stream: TcpStream) -> BotClient {
        let mut client = BotClient::upgraded(answer, stream);
        client.ready = client.frame().await;
        assert_eq!(client.ready["type"], "ready", "{}", client.ready);
        loop {
            let frame = client.frame().await;
            assert_eq!(frame["type"], "destinations.changed", "{frame}");
            let entries = frame["installations"].as_array().expect("a list");
            client.destinations.extend(entries.iter().cloned());
            if frame["more"] == false {
                return client;
            }
        }
    }

    /// Takes an upgraded connection and reads nothing from it, for a test of
    /// what comes first (a close, with no `ready`).
    pub fn upgraded(answer: Refused, stream: TcpStream) -> BotClient {
        BotClient::speaking(SUBPROTOCOL, answer, stream)
    }

    /// The connection that the sound goes over, opened with `ticket`.
    pub async fn sound(address: SocketAddr, ticket: &str) -> BotClient {
        let (path, protocol) = SOUND;
        let bearer = format!("Bearer {ticket}");
        let headers = [
            ("Authorization", bearer.as_str()),
            ("Sec-WebSocket-Protocol", protocol),
        ];
        let (answer, stream) = upgrade_at(address, path, &headers).await;
        BotClient::speaking(protocol, answer, stream)
    }

    fn speaking(protocol: &str, answer: Refused, stream: TcpStream) -> BotClient {
        assert_eq!(answer.status, 101, "{}", answer.head);
        let head = answer.head.to_ascii_lowercase();
        assert!(
            head.contains(&format!("\r\nsec-websocket-protocol: {protocol}\r\n")),
            "{head}"
        );
        BotClient {
            stream,
            ready: Value::Null,
            destinations: Vec::new(),
            records: VecDeque::new(),
            answer_pings: true,
            pings: 0,
            closed: None,
        }
    }

    /// Connects with `token`, which is expected to be let through the upgrade
    /// and closed before any `ready`; returns how.
    pub async fn closed_at_once(address: SocketAddr, token: &str) -> Closed {
        let (answer, stream) = upgrade(
            address,
            &[
                ("Authorization", &format!("Bearer {token}")),
                ("Sec-WebSocket-Protocol", SUBPROTOCOL),
            ],
        )
        .await;
        let mut client = BotClient::upgraded(answer, stream);
        let closed = client.close().await;
        assert!(
            client.records.is_empty(),
            "a frame came before the close: {:?}",
            client.records
        );
        closed
    }

    /// An upgrade with `authorization` as the header (none when `None`) and
    /// the right subprotocol, which is expected to be refused with HTTP.
    pub async fn refused(address: SocketAddr, authorization: Option<&str>) -> Refused {
        let mut headers = vec![("Sec-WebSocket-Protocol", SUBPROTOCOL)];
        if let Some(value) = authorization {
            headers.push(("Authorization", value));
        }
        let (answer, _stream) = upgrade(address, &headers).await;
        assert_ne!(answer.status, 101, "the upgrade was not refused");
        answer
    }

    /// How many `ping` frames the instance has sent so far.
    pub fn pings(&self) -> usize {
        self.pings
    }

    /// The `ready` frame.
    pub fn ready(&self) -> &Value {
        &self.ready
    }

    /// Where the bot may post, as the instance said it right after `ready`:
    /// the entries of `destinations.changed`.
    pub fn destinations(&self) -> &[Value] {
        &self.destinations
    }

    /// Whether the client answers the instance's `ping` frames with `pong`
    /// (it does, until told not to) while it reads. A client that has stopped
    /// answering keeps its socket open and says nothing.
    pub fn answer_pings(&mut self, answer: bool) {
        self.answer_pings = answer;
    }

    async fn write(&mut self, opcode: u8, payload: &[u8]) {
        let frame = encode_frame(true, opcode, payload, Some([7, 3, 9, 1]));
        self.stream.write_all(&frame).await.unwrap();
    }

    /// Sends a JSON frame.
    pub async fn send(&mut self, frame: &Value) {
        self.write(OP_TEXT, frame.to_string().as_bytes()).await;
    }

    pub async fn send_text(&mut self, text: &str) {
        self.write(OP_TEXT, text.as_bytes()).await;
    }

    pub async fn send_binary(&mut self, bytes: &[u8]) {
        self.write(OP_BINARY, bytes).await;
    }

    pub async fn pong(&mut self) {
        self.send(&json!({"type": "pong"})).await;
    }

    async fn read(&mut self, wait: Duration) -> Read {
        let mut head = [0u8; 2];
        match timeout(wait, self.stream.read_exact(&mut head)).await {
            Err(_) => return Read::Silent,
            Ok(Err(_)) => return Read::Gone,
            Ok(Ok(_)) => {}
        }
        let len = match head[1] & 0x7f {
            126 => {
                let mut bytes = [0u8; 2];
                self.stream.read_exact(&mut bytes).await.unwrap();
                usize::from(u16::from_be_bytes(bytes))
            }
            127 => {
                let mut bytes = [0u8; 8];
                self.stream.read_exact(&mut bytes).await.unwrap();
                u64::from_be_bytes(bytes) as usize
            }
            short => usize::from(short),
        };
        let mut payload = vec![0u8; len];
        if self.stream.read_exact(&mut payload).await.is_err() {
            return Read::Gone;
        }
        match head[0] & 0x0f {
            OP_TEXT => Read::Text(String::from_utf8(payload).expect("a text frame is UTF-8")),
            OP_BINARY => Read::Binary,
            OP_CLOSE => {
                let closed = payload.get(..2).map(|code| {
                    (
                        u16::from_be_bytes([code[0], code[1]]),
                        String::from_utf8_lossy(&payload[2..]).into_owned(),
                    )
                });
                // The answer to the close, so that the server's side is done.
                self.write(OP_CLOSE, &payload).await;
                Read::Close(closed)
            }
            OP_PING => {
                self.write(OP_PONG, &payload).await;
                Read::Control
            }
            _ => Read::Control,
        }
    }

    /// The next JSON frame within `wait`, or `None` when none came. The
    /// instance's `ping` frames are answered when the client answers pings,
    /// and shown to nobody. Panics when the socket closed instead.
    pub async fn frame_within(&mut self, wait: Duration) -> Option<Value> {
        if let Some(record) = self.records.pop_front() {
            return Some(record);
        }
        let deadline = tokio::time::Instant::now() + wait;
        loop {
            let left = deadline.saturating_duration_since(tokio::time::Instant::now());
            match self.read(left).await {
                Read::Text(text) => {
                    let frame: Value = serde_json::from_str(&text).expect("a JSON frame");
                    if frame["type"] == "ping" {
                        self.pings += 1;
                        if self.answer_pings {
                            self.pong().await;
                        }
                        continue;
                    }
                    return Some(frame);
                }
                Read::Silent => return None,
                Read::Control => {}
                Read::Close(closed) => {
                    self.closed = Some(closed.clone().unwrap_or((1005, String::new())));
                    panic!("the socket was closed ({closed:?}), expected a frame");
                }
                Read::Binary => panic!("the instance sent a binary message"),
                Read::Gone => panic!("the socket ended, expected a frame"),
            }
        }
    }

    /// The next JSON frame, within the patience of the tests.
    pub async fn frame(&mut self) -> Value {
        self.frame_within(PATIENCE)
            .await
            .expect("the instance sent a frame")
    }

    /// The next frame of `kind`, with others kept for later.
    pub async fn frame_of(&mut self, kind: &str) -> Value {
        self.frame_where(|frame| frame["type"] == kind).await
    }

    /// The next frame that `is` wanted, with others kept for later.
    pub async fn frame_where(&mut self, is: impl Fn(&Value) -> bool) -> Value {
        let mut kept = Vec::new();
        let found = loop {
            let frame = self.frame().await;
            if is(&frame) {
                break frame;
            }
            kept.push(frame);
        };
        for frame in kept.into_iter().rev() {
            self.records.push_front(frame);
        }
        found
    }

    /// Everything that arrives within `wait`, pings answered and left out.
    pub async fn frames_for(&mut self, wait: Duration) -> Vec<Value> {
        let deadline = tokio::time::Instant::now() + wait;
        let mut seen = Vec::new();
        loop {
            let left = deadline.saturating_duration_since(tokio::time::Instant::now());
            if left.is_zero() {
                return seen;
            }
            match self.frame_within(left).await {
                Some(frame) => seen.push(frame),
                None => return seen,
            }
        }
    }

    /// Waits for the instance to close the socket (answering frames that come
    /// first as `frame_within` does, and keeping them out of the way) and
    /// returns the code and reason. A socket that ends with no close frame is
    /// 1006, as a browser would call it.
    pub async fn close(&mut self) -> Closed {
        if let Some(closed) = self.closed.clone() {
            return closed;
        }
        let deadline = tokio::time::Instant::now() + PATIENCE;
        loop {
            let left = deadline.saturating_duration_since(tokio::time::Instant::now());
            match self.read(left).await {
                Read::Close(closed) => {
                    let closed = closed.unwrap_or((1005, String::new()));
                    self.closed = Some(closed.clone());
                    return closed;
                }
                Read::Text(text) => {
                    let frame: Value = serde_json::from_str(&text).expect("a JSON frame");
                    if frame["type"] == "ping" {
                        self.pings += 1;
                        if self.answer_pings {
                            self.pong().await;
                        }
                    } else {
                        self.records.push_back(frame);
                    }
                }
                Read::Gone => return (1006, String::new()),
                Read::Silent => panic!("the instance did not close the socket"),
                Read::Binary | Read::Control => {}
            }
        }
    }

    /// Says goodbye the way a worker does.
    pub async fn hang_up(mut self) {
        self.write(OP_CLOSE, &1000u16.to_be_bytes()).await;
        let _ = timeout(Duration::from_secs(5), self.close()).await;
    }
}
