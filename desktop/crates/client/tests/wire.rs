//! Exercise the public client over real HTTP and WebSocket connections.
//! Force a disconnect between a live echo and its journal acknowledgement.
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
use stellarr_client::chat_ops::ThreadChange;
use stellarr_client::{Client, Command, Credentials, Event, new_message_id, translation};
use tokio_tungstenite::tungstenite::{
    Message, WebSocket, accept_hdr,
    handshake::server::{Request, Response},
};

const LIMIT: Duration = Duration::from_secs(8);
struct Server {
    socket: TcpListener,
    origin: String,
    /// Whether the calls have the account, which they read once.
    account: AtomicBool,
}
impl Server {
    fn new() -> Self {
        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://{}", socket.local_addr().unwrap());
        Self {
            socket,
            origin,
            account: AtomicBool::new(false),
        }
    }
    fn accept(&self) -> TcpStream {
        self.accept_foreground("")
    }
    fn accept_foreground(&self, expected: &str) -> TcpStream {
        // The server's age, account preferences, social badges, what runs on
        // the voice channels and what is counted of channels nobody opened
        // race channel sync. Match complete request lines so unrelated
        // requests still fail the script.
        const BACKGROUND: [&str; 9] = [
            "GET /.well-known/stellarr/client",
            "GET /api/emoji",
            "GET /api/config/gifs",
            "GET /api/social",
            "GET /api/me",
            "GET /api/me/settings",
            "GET /api/me/app-badge",
            "GET /api/bots/roster",
            "GET /api/activities/live?server=srv",
        ];
        'next: loop {
            let socket = self.socket.accept().unwrap().0;
            socket.set_read_timeout(Some(LIMIT)).unwrap();
            let deadline = Instant::now() + LIMIT;
            let mut first = [0; 128];
            let path = loop {
                let n = socket.peek(&mut first).unwrap();
                // A lost hub ends the background reads, some of them between
                // connecting and asking.
                if n == 0 {
                    continue 'next;
                }
                assert!(Instant::now() < deadline);
                if let Some(end) = first[..n].iter().position(|&b| b == b'\n') {
                    let line = std::str::from_utf8(&first[..end]).unwrap();
                    let path = line.trim_end().trim_end_matches(" HTTP/1.1");
                    let unopened = path.starts_with("GET /api/channels/")
                        && (path.contains("/messages?limit=") || path.ends_with("/threads"));
                    // Counted once already, and again after a lost hub.
                    let recounted = path.ends_with("/messages/sync?after=0")
                        && !path.starts_with("GET /api/channels/general/");
                    if !unopened && !recounted && !BACKGROUND.contains(&path) {
                        return socket;
                    }
                    break path.to_owned();
                }
                if n == first.len() {
                    return socket;
                }
                std::thread::yield_now();
            };
            if path == expected {
                return socket;
            }
            let data = match path.as_str() {
                "GET /api/emoji" | "GET /api/activities/live?server=srv" => json!([]),
                path if path.ends_with("/threads") => json!([]),
                path if path.ends_with("/messages/sync?after=0") => {
                    json!({"changes":[],"nextCursor":"0","hasMore":false,"resetRequired":false})
                }
                path if path.contains("/messages?limit=") => {
                    json!({"messages":[],"syncCursor":"0","nextCursor":null})
                }
                "GET /api/social" => {
                    json!({"friends":[],"requests":[],"blocked":[],"conversations":[]})
                }
                "GET /api/me" => {
                    self.account.store(true, Ordering::Relaxed);
                    account()
                }
                _ => json!({"voice":{"soundboardVolume":72}}),
            };
            self.reply(socket, &path, data);
        }
    }
    /// Gives the calls the account, unless they have it: from here on
    /// only what a test does reads it.
    fn settle_account(&self) {
        if !self.account.swap(true, Ordering::Relaxed) {
            let path = "GET /api/me";
            self.reply(self.accept_foreground(path), path, account());
        }
    }
    fn reply(&self, stream: TcpStream, path: &str, data: Value) -> Value {
        self.respond(stream, path, Some(data))
    }
    fn respond(&self, stream: TcpStream, path: &str, data: Option<Value>) -> Value {
        self.answer(stream, path, "200 OK", data)
    }
    fn answer(&self, stream: TcpStream, path: &str, status: &str, data: Option<Value>) -> Value {
        self.answer_on("srv", stream, path, status, data)
    }
    /// Answers a request made on this server's behalf.
    fn answer_on(
        &self,
        server: &str,
        stream: TcpStream,
        path: &str,
        status: &str,
        data: Option<Value>,
    ) -> Value {
        let mut reader = BufReader::new(stream);
        let mut first = String::new();
        reader.read_line(&mut first).unwrap();
        assert_eq!(first.trim(), format!("{path} HTTP/1.1"));
        let mut headers = String::new();
        while reader.read_line(&mut headers).unwrap() > 0 && !headers.ends_with("\r\n\r\n") {}
        let headers = headers.to_ascii_lowercase();
        assert!(headers.contains(&format!("origin: {}\r\n", self.origin)));
        assert!(headers.contains("x-stellarr-client: desktop-linux\r\n"));
        assert!(headers.contains(&format!(
            "x-stellarr-client-version: {}\r\n",
            env!("CARGO_PKG_VERSION")
        )));
        let cookie = if path.ends_with("login") {
            "Set-Cookie: ignored=abc\r\nSet-Cookie: stellarr-dev-session=secret; path=/; httponly\r\n"
        } else if path.starts_with("GET /.well-known/") {
            assert!(!headers.contains("cookie: "));
            ""
        } else {
            assert!(headers.contains("cookie: stellarr-dev-session=secret\r\n"));
            assert!(headers.contains(&format!("x-stellarr-server: {server}\r\n")));
            ""
        };
        let len = headers
            .lines()
            .find_map(|s| s.strip_prefix("content-length: "))
            .unwrap_or("0")
            .parse()
            .unwrap();
        let mut body = vec![0; len];
        reader.read_exact(&mut body).unwrap();
        let Some(data) = data else {
            // The server received the POST, but the reply was lost.
            return serde_json::from_slice(&body).unwrap();
        };
        let data = data.to_string();
        // In one write: a client that gave the request up meanwhile would
        // refuse a second.
        let answer = format!(
            "HTTP/1.1 {status}\r\n{cookie}Content-Length: {}\r\nConnection: close\r\n\r\n{data}",
            data.len()
        );
        reader.into_inner().write_all(answer.as_bytes()).unwrap();
        if path == "POST /api/uploads/images" {
            assert!(headers.contains("multipart/form-data"));
            assert!(body.windows(7).any(|s| s == b"fixture"));
            Value::Null
        } else if body.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&body).unwrap()
        }
    }

    /// Takes the whole request and closes the connection without a word.
    fn respond_nothing(&self, stream: TcpStream, path: &str) {
        let mut reader = BufReader::new(stream);
        let mut head = String::new();
        while reader.read_line(&mut head).unwrap() > 0 && !head.ends_with("\r\n\r\n") {}
        assert!(head.starts_with(&format!("{path} HTTP/1.1\r\n")));
    }

    /// Takes a connection to the hub and says that it is ready.
    #[allow(clippy::result_large_err)]
    fn greet(&self, socket: TcpStream) -> WebSocket<TcpStream> {
        let mut ws = accept_hdr(socket, |request: &Request, mut response: Response| {
            assert_eq!(request.uri(), "/hubs/app?serverId=srv");
            assert_eq!(request.headers()["origin"], self.origin);
            assert_eq!(request.headers()["cookie"], "stellarr-dev-session=secret");
            assert_eq!(request.headers()["sec-websocket-protocol"], "stellarr.v1");
            response
                .headers_mut()
                .insert("sec-websocket-protocol", "stellarr.v1".parse().unwrap());
            Ok(response)
        })
        .unwrap();
        ws.send(Message::text(r#"{"type":"ready"}"#)).unwrap();
        ws
    }
    fn join(&self, socket: TcpStream) -> WebSocket<TcpStream> {
        let mut ws = self.greet(socket);
        let call: Value = serde_json::from_str(ws.read().unwrap().to_text().unwrap()).unwrap();
        assert_eq!(
            call,
            json!({"type":"call","id":1,"method":"JoinChannel","args":["general"]})
        );
        ws.send(Message::text(r#"{"type":"result","id":1,"value":null}"#))
            .unwrap();
        ws.send(Message::text(r#"{"type":"ping"}"#)).unwrap();
        ws
    }
    fn client(&self, cache_dir: Option<std::path::PathBuf>) -> (Client, mpsc::Receiver<()>) {
        let (tx, rx) = mpsc::channel();
        let client = Client::start(
            Credentials {
                origin: self.origin.clone(),
                server_id: Some("srv".into()),
                username: "test".into(),
                password: "dummy".into(),
                cache_dir,
            },
            move || {
                let _ = tx.send(());
            },
        )
        .unwrap();
        (client, rx)
    }
}

fn channel_event(client: &Client, rx: &mpsc::Receiver<()>, deadline: Instant) -> Event {
    loop {
        rx.recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap();
        match client.try_recv().unwrap() {
            Event::Voice(stellarr_client::voice::Update::Account(account)) => {
                assert!(account.arrivals);
                assert_eq!(account.voice.unwrap()["soundboardVolume"], 72);
            }
            Event::Social(stellarr_client::social::View::Sync(list)) => {
                assert!(
                    list.friends.is_empty()
                        && list.requests.is_empty()
                        && list.blocked.is_empty()
                        && list.conversations.is_empty()
                );
            }
            // Every channel's threads arrive on their own, whatever is tested.
            Event::Threads(_, threads) => assert!(threads.is_empty()),
            // So does what runs on the voice channels.
            Event::Running(all) => assert!(all.is_empty()),
            Event::Wants(..) | Event::Gif(stellarr_client::gifs::Update::Off) => {}
            // And what the account has chosen of translation: nothing.
            Event::Translation(translation::Update::Asks(_)) => {}
            Event::Translation(translation::Update::Account(choice, automatic)) => {
                assert!(!choice.on && !automatic);
            }
            event => return event,
        }
    }
}

fn account() -> Value {
    json!({"id":"user","preferences":{"joinLeaveSound":true}})
}
fn message(id: &str) -> Value {
    json!({"channelId":"general","id":id,"createdAt":"2025-01-01T10:00:00Z","content":id,
        "author":{"id":"user","displayName":"Test"}})
}
fn reply_bootstrap(server: &Server) {
    reply_bootstrap_reads(server, json!({}));
}
fn reply_bootstrap_reads(server: &Server, reads: Value) {
    server.reply(server.accept(),"GET /api/bootstrap",json!({
        "user":{"id":"user","displayName":"Test"},"server":{"id":"srv","name":"Server"},
        "channels":[{"kind":"voice","id":"v","name":"Call"},{"kind":"text","id":"general","name":"General"}],
        "channelReads":reads
    }));
}
fn bootstrap(server: &Server) -> (TcpStream, TcpStream) {
    bootstrap_reads(server, json!({}))
}
/// Signs in with these channel read marks. Returns the history and hub sockets.
fn bootstrap_reads(server: &Server, reads: Value) -> (TcpStream, TcpStream) {
    let login = server.reply(server.accept(), "POST /api/auth/login", json!({}));
    assert_eq!(
        login,
        json!({"username":"test","password":"dummy","keepSignedIn":false})
    );
    reply_bootstrap_reads(server, reads);
    history_and_hub(server)
}
/// The first history read and the hub connection race. Returns them in
/// that order.
fn history_and_hub(server: &Server) -> (TcpStream, TcpStream) {
    let (a, b) = (server.accept(), server.accept());
    let mut start = [0; 9];
    let deadline = Instant::now() + LIMIT;
    while a.peek(&mut start).unwrap() < start.len() {
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
    if start == *b"GET /hubs" {
        (b, a)
    } else {
        (a, b)
    }
}

fn script(server: Server, id: String) {
    let (history, hub) = bootstrap(&server);
    server.reply(
        history,
        "GET /api/channels/general/messages",
        json!({"messages":[message("1")],"syncCursor":"1","nextCursor":"a+b"}),
    );
    let mut ws = server.join(hub);
    let sync = "GET /api/channels/general/messages/sync?after=1";
    server.reply(
        server.accept(),
        sync,
        json!({"changes":[],"nextCursor":"1","hasMore":false,"resetRequired":false}),
    );
    server.reply(
        server.accept(),
        "GET /api/channels/general/messages?cursor=a%2Bb",
        json!({"messages":[message("0")],"nextCursor":null,"syncCursor":"2"}),
    );
    let body = server.reply(
        server.accept(),
        "POST /api/channels/general/messages",
        message("2"),
    );
    assert_eq!(body, json!({"content":"2","clientMessageId":id}));
    ws.send(Message::text(
        json!({"type":"event","name":"MessageCreated","data":message("2")}).to_string(),
    ))
    .unwrap();
    drop(ws);
    let mut ws = server.join(server.accept());
    server.reply(server.accept(),"GET /api/bootstrap",json!({
        "user":{"id":"user","displayName":"Test"},"server":{"id":"srv","name":"Renamed"},
        "sections":[{"id":"s","name":"Group"},{"id":"t","name":"Second"}],
        "channels":[{"kind":"text","id":"general","name":"General","sectionId":"s"},{"kind":"voice","id":"v","name":"Call","sectionId":"s"}]
    }));
    server.reply(
        server.accept(),
        "GET /api/channels/general/messages",
        json!({"messages":[message("2")],"syncCursor":"3","nextCursor":null}),
    );
    server.reply(server.accept(),sync,json!({"changes":[{"kind":"upsert","cursor":"2","messageId":"2","message":message("2")}],"nextCursor":"2","hasMore":true,"resetRequired":false}));
    server.reply(server.accept(),"GET /api/channels/general/messages/sync?after=2",json!({"changes":[{"kind":"upsert","cursor":"3","messageId":"3","message":message("3")}],"nextCursor":"3","hasMore":false,"resetRequired":false}));
    // A permutation of known IDs is complete. Any speculative bootstrap
    // request here would violate the next scripted HTTP exchange (logout).
    for (name, data) in [
        (
            "SectionOrderChanged",
            json!({"serverId":"other","sectionIds":[]}),
        ),
        (
            "SectionOrderChanged",
            json!({"serverId":"srv","sectionIds":["t","s"]}),
        ),
        (
            "ChannelLayoutChanged",
            json!({"serverId":"srv","channels":[{"id":"v","sectionId":"t"},{"id":"general","sectionId":"s"}]}),
        ),
        ("ServerUpdated", json!({"id":"srv","name":"Studio"})),
    ] {
        ws.send(Message::text(
            json!({"type":"event","name":name,"data":data}).to_string(),
        ))
        .unwrap();
    }
    let mut edited = message("3");
    edited["content"] = json!("edited");
    edited["editedAt"] = json!("2025-01-01T10:01:00Z");
    ws.send(Message::text(
        json!({"type":"event","name":"MessageUpdated","data":edited}).to_string(),
    ))
    .unwrap();
    ws.send(Message::text(r#"{"type":"event","name":"MessageDeleted","data":{"channelId":"general","messageId":"1"}}"#)).unwrap();
    server.reply(server.accept(), "POST /api/auth/logout", json!({}));
}

#[test]
fn reconnect_replays_journal_without_duplicating_post_or_advancing_on_prepend() {
    let server = Server::new();
    let (client, rx) = server.client(None);
    let id = new_message_id();
    let send_id = id.clone();
    let handle = std::thread::spawn(move || script(server, id));
    let mut lives = 0;
    let mut rows = Vec::new();
    let mut ack = false;
    let mut lost = false;
    let mut refreshed = false;
    let mut permutations = 0;
    let mut renamed = false;
    let mut thread_changes = Vec::new();
    let deadline = Instant::now() + LIMIT;
    loop {
        match channel_event(&client, &rx, deadline) {
            Event::Bootstrap { channels, .. } => assert_eq!(channels.len(), 1),
            Event::Status("Live") => {
                lives += 1;
                if lives == 1 {
                    assert_eq!(rows, ["1"]);
                    assert!(client.command(Command::Older("general".into())));
                    assert!(client.command(Command::Send {
                        channel_id: "general".into(),
                        content: "2".into(),
                        client_message_id: send_id.clone()
                    }));
                } else {
                    assert!(ack && lost && refreshed);
                    assert_eq!(rows, ["0", "1", "2", "3"]);
                }
            }
            Event::ServerUpdated(server) => {
                assert_eq!(server.name, "Studio");
                renamed = true;
            }
            Event::ChannelLayout {
                layout,
                context: None,
            } => {
                assert_eq!(layout.sections[0].id, "t");
                permutations += 1;
                if permutations == 2 {
                    assert_eq!(layout.rooms[0].id, "v");
                    assert_eq!(layout.rooms[0].section_id.as_deref(), Some("t"));
                }
            }
            Event::ChannelLayout {
                layout,
                context: Some(context),
            } => {
                assert_eq!(context.server.name, "Renamed");
                assert!(lost);
                assert_eq!(layout.sections[0].name, "Group");
                assert_eq!(layout.rooms[0].id, "general");
                assert_eq!(layout.rooms[1].section_id.as_deref(), Some("s"));
                refreshed = true;
            }
            Event::ThreadChanged(channel, change) => {
                assert_eq!(channel, "general");
                thread_changes.push(change);
            }
            Event::Status("Reconnecting") => lost = true,
            Event::Changed(c) => assert!(
                lost && c.account_queue && c.inbox && c.events && c.emoji && c.commands && c.given
            ),
            Event::Snapshot { messages, .. } => {
                rows = messages.iter().map(|m| m.content.clone()).collect();
                if rows == ["0", "2", "edited"] {
                    assert!(client.command(Command::Logout))
                }
            }
            Event::Sent(id) => {
                assert_eq!(send_id, id);
                ack = true;
            }
            Event::Ended("Wylogowano.") => break,
            Event::Status(_) => {}
            other => panic!("Unexpected event {other:?}"),
        }
    }
    assert!(renamed);
    assert_eq!(
        thread_changes,
        [
            ThreadChange::Edited("3".into()),
            ThreadChange::Removed("1".into())
        ]
    );
    assert_eq!(permutations, 2);
    assert_eq!(lives, 2);
    handle.join().unwrap();
}

#[test]
fn unread_boundary_follows_the_read_mark_and_leaving_marks_at_once() {
    let server = Server::new();
    let (client, rx) = server.client(None);
    let handle = std::thread::spawn(move || {
        let (history, hub) = bootstrap_reads(&server, json!({"general":"2025-01-01T10:00:30Z"}));
        let other = |id: &str, at: &str| {
            let mut m = message(id);
            m["createdAt"] = json!(at);
            m["author"]["id"] = json!("other");
            m
        };
        let page = json!({"messages":[message("1"),other("2","2025-01-01T10:01:00Z"),other("3","2025-01-01T10:02:00Z")],
            "syncCursor":"1","nextCursor":null});
        let quiet = json!({"changes":[],"nextCursor":"1","hasMore":false,"resetRequired":false});
        let sync = "GET /api/channels/general/messages/sync?after=1";
        server.reply(history, "GET /api/channels/general/messages", page.clone());
        let ws = server.join(hub);
        server.reply(server.accept(), sync, quiet.clone());
        // The hub drops and the history is fetched again. The line stays put.
        drop(ws);
        let mut ws = server.join(server.accept());
        reply_bootstrap_reads(&server, json!({"general":"2025-01-01T10:00:30Z"}));
        server.reply(server.accept(), "GET /api/channels/general/messages", page);
        server.reply(server.accept(), sync, quiet);
        let read = |ws: &mut WebSocket<TcpStream>, at: &str| {
            ws.send(Message::text(
                json!({"type":"event","name":"ChannelReadChanged",
                    "data":{"channelId":"general","lastReadAt":at}})
                .to_string(),
            ))
            .unwrap()
        };
        // Another session reads the first unread message.
        read(&mut ws, "2025-01-01T10:01:00Z");
        // Leaving sends one receipt, after the local mark already moved.
        server.reply(
            server.accept(),
            "PUT /api/channels/general/read",
            json!({"channelId":"general","lastReadAt":"2025-01-01T10:02:00Z"}),
        );
        read(&mut ws, "2025-01-01T10:03:00Z");
        server.reply(server.accept(), "POST /api/auth/logout", json!({}));
    });
    let deadline = Instant::now() + LIMIT;
    let mut lines = Vec::new();
    let mut counts = Vec::new();
    let mut reconnected = false;
    loop {
        match channel_event(&client, &rx, deadline) {
            Event::Snapshot {
                messages,
                unread_from,
                ..
            } if messages.len() == 3 => {
                if lines.last() != Some(&unread_from) {
                    lines.push(unread_from.clone());
                }
                match unread_from.as_deref() {
                    Some("3") => assert!(client.command(Command::Read("general".into()))),
                    None => assert!(client.command(Command::Logout)),
                    _ => {}
                }
            }
            Event::Unread(id, n) => {
                assert_eq!(id, "general");
                counts.push(n);
            }
            Event::Ended("Wylogowano.") => break,
            Event::Status("Reconnecting") => reconnected = true,
            Event::Bootstrap { .. }
            | Event::Status(_)
            | Event::Snapshot { .. }
            | Event::Read(_)
            | Event::ChannelLayout { .. }
            | Event::Changed(_) => {}
            other => panic!("Unexpected event {other:?}"),
        }
    }
    assert!(reconnected);
    assert_eq!(lines, [Some("2".into()), Some("3".into()), None]);
    assert!(counts.ends_with(&[1, 0, 0]), "{counts:?}");
    handle.join().unwrap();
}

#[test]
fn a_lost_room_leaves_in_place_without_starting_over() {
    let server = Server::new();
    let (client, rx) = server.client(None);
    let worker = std::thread::spawn(move || {
        server.reply(server.accept(), "POST /api/auth/login", json!({}));
        let user = json!({"id":"user","displayName":"Test"});
        let srv = json!({"id":"srv","name":"Server"});
        let voice = json!({"kind":"voice","id":"v","name":"Call"});
        let other = json!({"kind":"text","id":"other","name":"Other"});
        server.reply(
            server.accept(),
            "GET /api/bootstrap",
            json!({"user":user.clone(),"server":srv.clone(),
            "channels":[voice.clone(),{"kind":"text","id":"general","name":"General"},other.clone()]}),
        );
        let (history, hub) = history_and_hub(&server);
        server.reply(
            history,
            "GET /api/channels/general/messages",
            json!({"messages":[message("1")],"syncCursor":"1","nextCursor":null}),
        );
        let mut ws = server.join(hub);
        let quiet = |cursor: &str| json!({"changes":[],"nextCursor":cursor,"hasMore":false,"resetRequired":false});
        server.reply(
            server.accept(),
            "GET /api/channels/general/messages/sync?after=1",
            quiet("1"),
        );
        // Another admin deletes the open room. That is no reordering, so the
        // worker reads the server again, and only that.
        ws.send(Message::text(json!({"type":"event","name":"ChannelLayoutChanged",
            "data":{"serverId":"srv","channels":[{"id":"v","sectionId":null},{"id":"other","sectionId":null}]}}).to_string()))
        .unwrap();
        server.reply(
            server.accept(),
            "GET /api/bootstrap",
            json!({"user":user,"server":srv,"channels":[voice,other]}),
        );
        // The app moves to the room left, on the same connection.
        let call: Value = loop {
            let frame = ws.read().unwrap();
            if frame.is_text() {
                break serde_json::from_str(frame.to_text().unwrap()).unwrap();
            }
        };
        let id = call["id"].clone();
        assert_eq!(
            (&call["method"], &call["args"]),
            (&json!("JoinChannel"), &json!(["other"]))
        );
        ws.send(Message::text(
            json!({"type":"result","id":id,"value":null}).to_string(),
        ))
        .unwrap();
        let mut row = message("7");
        row["channelId"] = json!("other");
        server.reply(
            server.accept(),
            "GET /api/channels/other/messages",
            json!({"messages":[row],"syncCursor":"7","nextCursor":null}),
        );
        server.reply(
            server.accept(),
            "GET /api/channels/other/messages/sync?after=7",
            quiet("7"),
        );
        ws.send(Message::text(
            json!({"type":"event","name":"SessionEnded","data":{}}).to_string(),
        ))
        .unwrap()
    });
    let deadline = Instant::now() + LIMIT;
    let mut starts = 0;
    let mut moved = false;
    let mut rows = Vec::new();
    loop {
        match channel_event(&client, &rx, deadline) {
            Event::Bootstrap { channels, .. } => {
                starts += 1;
                assert_eq!(channels.len(), 2);
            }
            Event::ChannelLayout {
                layout,
                context: Some(_),
            } => {
                assert!(layout.rooms.iter().all(|r| r.id != "general"));
                // The lost room is refused; the one left is not.
                assert!(client.command(Command::Select("general".into())));
                assert!(client.command(Command::Select("other".into())));
                moved = true;
            }
            Event::Snapshot { messages, .. } if !messages.is_empty() => {
                rows = messages.iter().map(|m| m.content.clone()).collect();
            }
            Event::Ended(_) => break,
            _ => {}
        }
    }
    worker.join().unwrap();
    // One start for the whole session: the call and every service it runs
    // went on through the loss.
    assert_eq!(starts, 1);
    assert!(moved);
    assert_eq!(rows, ["7"]);
}

#[test]
fn login_never_follows_credential_redirects() {
    let server = Server::new();
    let trap = Server::new();
    let (client, rx) = server.client(None);
    let mut stream = server.accept();
    let mut buffer = [0; 1024];
    assert!(stream.read(&mut buffer).unwrap() > 0);
    write!(
        stream,
        "HTTP/1.1 307 Temporary Redirect\r\nLocation: {}/elsewhere\r\nContent-Length: 0\r\n\r\n",
        trap.origin
    )
    .unwrap();
    for _ in 0..2 {
        rx.recv_timeout(LIMIT).unwrap();
    }
    assert!(matches!(
        client.try_recv(),
        Some(Event::Status("Connecting"))
    ));
    assert!(matches!(client.try_recv(), Some(Event::Ended(_))));
    trap.socket.set_nonblocking(true).unwrap();
    assert_eq!(
        trap.socket.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

#[test]
fn authorized_warm_start_renders_before_sync_then_resets_and_purges_on_revocation() {
    use stellarr_cache::{Cache, HistoryPage, Scope};
    let server = Server::new();
    let dir = std::env::temp_dir().join(new_message_id());
    let scope = Scope {
        origin: server.origin.clone(),
        server_id: "srv".into(),
        user_id: "user".into(),
        channel_id: "general".into(),
    };
    let mut cache = Cache::new(scope.clone(), 1000);
    assert!(cache.replace(HistoryPage {
        messages: vec![serde_json::from_value(message("cached")).unwrap()],
        next_cursor: None,
        sync_cursor: "7".into()
    }));
    cache.save(&dir).unwrap();
    let (client, rx) = server.client(Some(dir.clone()));
    let (sync, hub) = bootstrap(&server);
    let next = || channel_event(&client, &rx, Instant::now() + LIMIT);
    assert!(matches!(next(), Event::Status("Connecting")));
    assert!(matches!(next(), Event::Status("Opening")));
    assert!(matches!(next(), Event::Bootstrap { .. }));
    assert!(matches!(next(),Event::Snapshot{messages,..} if messages[0].id=="cached"));
    server.reply(
        sync,
        "GET /api/channels/general/messages/sync?after=7",
        json!({"changes":[],"nextCursor":"8","hasMore":false,"resetRequired":true}),
    );
    server.reply(
        server.accept(),
        "GET /api/channels/general/messages",
        json!({"messages":[message("fresh")],"syncCursor":"9","nextCursor":null}),
    );
    let mut ws = server.join(hub);
    server.reply(
        server.accept(),
        "GET /api/channels/general/messages",
        json!({"messages":[message("fresh")],"syncCursor":"9","nextCursor":null}),
    );
    server.reply(
        server.accept(),
        "GET /api/channels/general/messages/sync?after=9",
        json!({"changes":[],"nextCursor":"9","hasMore":false,"resetRequired":false}),
    );
    assert!(matches!(next(),Event::Snapshot{messages,..} if messages.is_empty()));
    assert!(
        matches!(next(),Event::Snapshot{messages,..} if messages.len()==1 && messages[0].id=="fresh")
    );
    assert!(matches!(next(), Event::Status("Live")));
    assert!(
        Cache::load(&dir, scope.clone(), 1000)
            .unwrap()
            .get("fresh")
            .is_some()
    );
    ws.send(Message::text(
        r#"{"type":"event","name":"ServerAccessRevoked","data":{"serverId":"srv"}}"#,
    ))
    .unwrap();
    assert!(matches!(next(), Event::Stopped(_)));
    assert!(Cache::load(&dir, scope, 1000).unwrap().is_empty());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn unavailable_cache_warns_after_bootstrap_and_in_terminal_event() {
    for expired in [false, true] {
        let server = Server::new();
        // A regular file in place of a directory fails consistently even
        // under privileged test runners and on Windows.
        let blocked = std::env::temp_dir().join(new_message_id());
        std::fs::File::create_new(&blocked).unwrap();
        let (client, rx) = server.client(Some(blocked.clone()));
        let (history, hub) = bootstrap(&server);
        let next = || channel_event(&client, &rx, Instant::now() + LIMIT);
        assert!(matches!(next(), Event::Status("Connecting")));
        assert!(matches!(next(), Event::Status("Opening")));
        assert!(matches!(next(), Event::Bootstrap { .. }));
        assert!(matches!(
            next(),
            Event::Error("Błąd lokalnej pamięci wiadomości.")
        ));
        server.reply(
            history,
            "GET /api/channels/general/messages",
            json!({"messages":[],"syncCursor":"0","nextCursor":null}),
        );
        let mut ws = server.join(hub);
        server.reply(
            server.accept(),
            "GET /api/channels/general/messages/sync?after=0",
            json!({"changes":[],"nextCursor":"0","hasMore":false,"resetRequired":false}),
        );
        assert!(matches!(next(), Event::Snapshot { .. }));
        assert!(matches!(next(), Event::Error(_))); // Initial cache save.
        assert!(matches!(next(), Event::Status("Live")));
        if expired {
            ws.send(Message::text(
                r#"{"type":"event","name":"SessionEnded","data":{}}"#,
            ))
            .unwrap();
            assert!(matches!(
                next(),
                Event::Ended("Koniec sesji. Nie usunięto lokalnej historii.")
            ));
        } else {
            assert!(client.command(Command::Logout));
            server.reply(server.accept(), "POST /api/auth/logout", json!({}));
            assert!(matches!(
                next(),
                Event::Ended("Wylogowano. Nie usunięto lokalnej historii.")
            ));
        }
        std::fs::remove_file(blocked).unwrap();
    }
}

#[test]
fn retry_after_lost_attachment_post_replays_the_same_body_without_a_second_upload() {
    use stellarr_client::chat_ops::{Op, ResultView};
    let server = Server::new();
    let (client, rx) = server.client(None);
    let nonce = new_message_id();
    let id = nonce.clone();
    let handle = std::thread::spawn(move || {
        let (history, hub) = bootstrap(&server);
        server.reply(
            history,
            "GET /api/channels/general/messages",
            json!({"messages":[],"syncCursor":"0","nextCursor":null}),
        );
        let _ws = server.join(hub);
        server.reply(
            server.accept(),
            "GET /api/channels/general/messages/sync?after=0",
            json!({"changes":[],"nextCursor":"0","hasMore":false,"resetRequired":false}),
        );
        let file = json!({"id":"asset-1","name":"clip.webm","size":7,"contentType":"video/webm"});
        server.reply(server.accept(), "POST /api/uploads/images", file.clone());
        let second = json!({"id":"asset-2","name":"two.webm","size":7,"contentType":"video/webm"});
        server.reply(server.accept(), "POST /api/uploads/images", second.clone());
        let target = "POST /api/channels/general/messages";
        let original = server.respond(server.accept(), target, None);
        assert_eq!(
            original,
            json!({"content":"opis","clientMessageId":id,"attachmentIds":["asset-1","asset-2"]})
        );
        let mut saved = message(&id);
        saved["content"] = json!("opis");
        saved["attachments"] = json!([second, file]);
        assert_eq!(server.reply(server.accept(), target, saved), original);
        server.reply(server.accept(), "POST /api/auth/logout", json!({}));
    });
    let dir = std::env::temp_dir().join(new_message_id());
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("clip.webm");
    std::fs::write(&path, b"fixture").unwrap();
    let second = dir.join("two.webm");
    std::fs::write(&second, b"fixture").unwrap();
    let deadline = Instant::now() + LIMIT;
    let mut retries = 0;
    let mut acknowledged = false;
    loop {
        match channel_event(&client, &rx, deadline) {
            Event::Status("Live") => assert!(client.command(Command::Chat(
                "general".into(),
                Op::Upload(
                    vec![path.clone(), second.clone()],
                    "opis".into(),
                    nonce.clone()
                )
            ))),
            Event::Chat(_, ResultView::Posting) => {}
            Event::Chat(channel, ResultView::UploadPending(ticket, _)) => {
                retries += 1;
                // The original file can disappear while the app awaits a retry.
                std::fs::remove_dir_all(&dir).unwrap();
                assert!(client.command(Command::Chat(channel, Op::RetryUpload(ticket))));
            }
            Event::Snapshot { messages, .. } if !messages.is_empty() => {
                assert_eq!(messages.len(), 1);
                assert_eq!(messages[0].id, nonce);
                assert_eq!(messages[0].attachments[1].id, "asset-1");
                acknowledged = true;
            }
            Event::Chat(_, ResultView::Done) => assert!(client.command(Command::Logout)),
            Event::Ended("Wylogowano.") => break,
            Event::Bootstrap { .. } | Event::Status(_) | Event::Snapshot { .. } => {}
            other => panic!("Unexpected event {other:?}"),
        }
    }
    assert!(acknowledged);
    assert_eq!(retries, 1);
    handle.join().unwrap();
}

#[test]
fn stalled_transfers_allow_cancellation_and_session_end() {
    use stellarr_client::chat_ops::{Op, ResultView};
    let server = Server::new();
    let (client, rx) = server.client(None);
    let (ready, started) = mpsc::channel();
    let handle = std::thread::spawn(move || {
        let (history, hub) = bootstrap(&server);
        let mut row = message("1");
        row["attachments"] =
            json!([{"id":"asset","name":"media.webm","size":7,"contentType":"video/webm"}]);
        server.reply(
            history,
            "GET /api/channels/general/messages",
            json!({"messages":[row],"syncCursor":"0","nextCursor":null}),
        );
        let mut ws = server.join(hub);
        server.reply(
            server.accept(),
            "GET /api/channels/general/messages/sync?after=0",
            json!({"changes":[],"nextCursor":"0","hasMore":false,"resetRequired":false}),
        );
        let mut open = Vec::new();
        for (i, expected) in [
            "POST /api/uploads/images",
            "GET /assets/asset",
            "POST /api/uploads/images",
        ]
        .iter()
        .enumerate()
        {
            let stream = server.accept();
            let mut reader = BufReader::new(stream);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert_eq!(line.trim(), format!("{expected} HTTP/1.1"));
            // Deliberately leave the request unanswered.
            ready.send(()).unwrap();
            open.push(reader);
            if i == 1 {
                continue;
            }
            if i == 2 {
                ws.send(Message::text(
                    r#"{"type":"event","name":"SessionEnded","data":{}}"#,
                ))
                .unwrap();
            }
            for mut reader in open.drain(..) {
                let mut discarded = Vec::new();
                if let Err(e) = reader.read_to_end(&mut discarded) {
                    assert!(matches!(
                        e.kind(),
                        std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::ConnectionAborted
                    ));
                }
            }
        }
    });
    let dir = std::env::temp_dir().join(new_message_id());
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("clip.webm");
    std::fs::write(&path, b"fixture").unwrap();
    let next = || channel_event(&client, &rx, Instant::now() + LIMIT);
    while !matches!(next(), Event::Status("Live")) {}
    let start = |op| {
        assert!(client.command(Command::Chat("general".into(), op)));
        started.recv_timeout(LIMIT).unwrap();
    };
    let upload = || Op::Upload(vec![path.clone()], String::new(), new_message_id());
    start(upload());
    assert!(client.command(Command::Chat("general".into(), Op::CancelTransfer)));
    assert!(matches!(next(), Event::Chat(_, ResultView::Cancelled)));
    // A file being saved leaves room for an upload, and both end with the
    // session.
    start(Op::Download("1".into(), "asset".into()));
    start(upload());
    assert!(matches!(next(), Event::Ended(_)));
    std::fs::remove_dir_all(dir).unwrap();
    handle.join().unwrap();
}

#[test]
fn typing_notices_cross_only_the_active_websocket_and_carry_no_draft() {
    let server = Server::new();
    let (client, rx) = server.client(None);
    let (crossed, first) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        let (history, hub) = bootstrap(&server);
        server.reply(
            history,
            "GET /api/channels/general/messages",
            json!({"messages":[message("1")],"syncCursor":"1","nextCursor":null}),
        );
        let mut ws = server.join(hub);
        server.reply(
            server.accept(),
            "GET /api/channels/general/messages/sync?after=1",
            json!({"changes":[],"nextCursor":"1","hasMore":false,"resetRequired":false}),
        );
        let call: Value = serde_json::from_str(ws.read().unwrap().to_text().unwrap()).unwrap();
        assert_eq!(
            call,
            json!({"type":"send","method":"SendTyping","args":["general"]})
        );
        crossed.send(()).unwrap();
        // The receipt was asked for after all three notices, so the client
        // has taken the last by now. Each ping is one more turn of its
        // socket, where a notice it had let out would cross.
        server.reply(
            server.accept(),
            "PUT /api/channels/general/read",
            json!({"channelId":"general","lastReadAt":"2025-01-01T11:00:00Z"}),
        );
        const PINGS: u8 = 32;
        for i in 1..=PINGS {
            ws.send(Message::Ping(vec![i].into())).unwrap()
        }
        loop {
            match ws.read().unwrap() {
                Message::Pong(last) if last[..] == [PINGS] => break,
                Message::Pong(_) => {}
                other => panic!("crossed: {other:?}"),
            }
        }
        for (room, id) in [
            ("general", "user"),
            ("other", "stranger"),
            ("general", "other"),
        ] {
            ws.send(Message::text(json!({"type":"event","name":"TypingChanged","data":{"channelId":room,"userId":id,"displayName":"Mira","expiresAt":"2099-01-01T10:00:00Z"}}).to_string())).unwrap();
        }
        ws.send(Message::text(
            json!({"type":"event","name":"SessionEnded","data":{}}).to_string(),
        ))
        .unwrap()
    });
    let deadline = Instant::now() + LIMIT;
    let mut count = 0;
    loop {
        match channel_event(&client, &rx, deadline) {
            Event::Status("Live") => {
                let at = Instant::now();
                let typing = |room: &str| client.command(Command::Typing(room.into(), at));
                assert!(typing("other") && typing("general"));
                // Too soon after the first, and with the way free for it.
                first.recv_timeout(LIMIT).unwrap();
                assert!(typing("general"));
                assert!(client.command(Command::MarkRead("general".into())));
            }
            Event::Typing(n) => {
                assert_eq!(n.user_id, "other");
                assert_eq!(n.channel_id, "general");
                assert_eq!(n.display_name, "Mira");
                count += 1;
            }
            Event::Ended(_) => break,
            _ => {}
        }
    }
    worker.join().unwrap();
    assert_eq!(count, 1);
}

#[test]
fn own_availability_and_status_are_saved_and_said_again_after_a_reconnect() {
    let server = Server::new();
    let (client, rx) = server.client(None);
    let worker = std::thread::spawn(move || {
        let (history, hub) = bootstrap(&server);
        server.reply(
            history,
            "GET /api/channels/general/messages",
            json!({"messages":[message("1")],"syncCursor":"1","nextCursor":null}),
        );
        let mut ws = server.join(hub);
        server.reply(
            server.accept(),
            "GET /api/channels/general/messages/sync?after=1",
            json!({"changes":[],"nextCursor":"1","hasMore":false,"resetRequired":false}),
        );
        let told = json!({"type":"send","method":"SetPresence","args":["dnd"]});
        let heard = |ws: &mut WebSocket<TcpStream>| -> Value {
            serde_json::from_str(ws.read().unwrap().to_text().unwrap()).unwrap()
        };
        assert_eq!(heard(&mut ws), told);
        // One field: the rest of the profile may be changing elsewhere.
        let body = server.reply(
            server.accept(),
            "PATCH /api/me",
            json!({"id":"user","customStatus":"Away"}),
        );
        assert_eq!(body, json!({"customStatus":" Away"}));
        // What the server said before the choice reached it comes late.
        for presence in ["online", "dnd"] {
            let data = json!({"userId":"user","presence":presence});
            let event = json!({"type":"event","name":"PresenceChanged","data":data});
            ws.send(Message::text(event.to_string())).unwrap();
        }
        drop(ws);
        let mut ws = server.join(server.accept());
        assert_eq!(heard(&mut ws), told);
    });
    let deadline = Instant::now() + LIMIT;
    let (mut presence, mut status) = (vec![], None);
    while presence.is_empty() || status.is_none() {
        match channel_event(&client, &rx, deadline) {
            Event::Status("Live") => {
                assert!(client.command(Command::Presence("dnd".into())));
                assert!(client.command(Command::CustomStatus(" Away".into())));
            }
            Event::Presence(id, value) => presence.push((id, value)),
            Event::CustomStatus(text) => status = Some(text),
            _ => {}
        }
    }
    assert_eq!(presence, [("user".into(), "dnd".into())]);
    assert_eq!(status.as_deref(), Some("Away"));
    worker.join().unwrap();
}

#[test]
fn rail_marks_known_text_channels_read_and_drops_other_ids() {
    let server = Server::new();
    let (client, rx) = server.client(None);
    // The session ends once the receipt's answer has been seen, so the end
    // cannot overtake it.
    let (seen, wait) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        let (history, hub) = bootstrap(&server);
        server.reply(
            history,
            "GET /api/channels/general/messages",
            json!({"messages":[message("1")],"syncCursor":"1","nextCursor":null}),
        );
        let mut ws = server.join(hub);
        server.reply(
            server.accept(),
            "GET /api/channels/general/messages/sync?after=1",
            json!({"changes":[],"nextCursor":"1","hasMore":false,"resetRequired":false}),
        );
        // The voice room and the unknown ID never reach the API.
        server.reply(
            server.accept(),
            "PUT /api/channels/general/read",
            json!({"channelId":"general","lastReadAt":"2025-01-01T11:00:00Z"}),
        );
        let _ = wait.recv_timeout(LIMIT);
        ws.send(Message::text(
            json!({"type":"event","name":"SessionEnded","data":{}}).to_string(),
        ))
        .unwrap()
    });
    let deadline = Instant::now() + LIMIT;
    let mut cleared = false;
    loop {
        match channel_event(&client, &rx, deadline) {
            Event::Status("Live") => {
                for id in ["v", "elsewhere", "general"] {
                    assert!(client.command(Command::MarkRead(id.into())))
                }
            }
            Event::Unread(id, 0) if id == "general" => {
                cleared = true;
                let _ = seen.send(());
            }
            Event::Ended(_) => break,
            _ => {}
        }
    }
    worker.join().unwrap();
    assert!(cleared);
}

#[test]
fn preview_events_update_only_the_visible_row_and_reconnect_repairs_a_missed_clear() {
    let server = Server::new();
    let (client, rx) = server.client(None);
    let worker = std::thread::spawn(move || {
        let (history, hub) = bootstrap(&server);
        let mut row = message("1");
        row["content"] = "Mapa https://example.test/route".into();
        let card = json!({"id":"p","domain":"example.test","url":"https://example.test/route","title":"Mapa","description":"12 km","thumbnailUrl":"https://example.invalid/tracker"});
        row["embeds"] = json!([card]);
        server.reply(
            history,
            "GET /api/channels/general/messages",
            json!({"messages":[row],"syncCursor":"1","nextCursor":null}),
        );
        let mut ws = server.join(hub);
        let sync = "GET /api/channels/general/messages/sync?after=1";
        let unchanged =
            json!({"changes":[],"nextCursor":"1","hasMore":false,"resetRequired":false});
        server.reply(server.accept(), sync, unchanged.clone());
        for (room, id, cards) in [
            ("other", "1", json!([])),
            ("general", "missing", json!([card])),
            ("general", "1", json!([])),
            ("general", "1", json!([])),
            ("general", "1", json!([card])),
        ] {
            ws.send(Message::text(json!({"type":"event","name":"MessageEmbedsUpdated","data":{"channelId":room,"messageId":id,"embeds":cards}}).to_string())).unwrap();
        }
        drop(ws);
        let mut ws = server.join(server.accept());
        reply_bootstrap(&server);
        row["embeds"] = json!([]);
        server.reply(
            server.accept(),
            "GET /api/channels/general/messages",
            json!({"messages":[row],"syncCursor":"1","nextCursor":null}),
        );
        server.reply(server.accept(), sync, unchanged);
        ws.send(Message::text(
            json!({"type":"event","name":"SessionEnded","data":{}}).to_string(),
        ))
        .unwrap()
    });
    let deadline = Instant::now() + LIMIT;
    let mut seen = Vec::new();
    let mut detached = Vec::new();
    loop {
        match channel_event(&client, &rx, deadline) {
            Event::Snapshot { messages, .. } if !messages.is_empty() => {
                assert_eq!(messages.len(), 1);
                assert_eq!(messages[0].content, "Mapa https://example.test/route");
                seen.push(messages[0].embeds.len());
            }
            Event::ThreadMetadata(channel, id) => {
                assert_eq!(channel, "general");
                detached.push(id)
            }
            Event::Ended(_) => break,
            _ => {}
        }
    }
    worker.join().unwrap();
    assert_eq!(seen, [1, 0, 1, 0]);
    assert_eq!(detached, ["missing", "1", "1", "1"]);
}

#[test]
fn account_echo_timeout_and_reconnect_revalidation() {
    use stellarr_client::social::{Op, View};
    let server = Server::new();
    let (client, rx) = server.client(None);
    let (history, hub) = bootstrap(&server);
    let page = json!({"messages":[message("1")],"syncCursor":"1","nextCursor":null});
    let journal = json!({"changes":[],"nextCursor":"1","hasMore":false,"resetRequired":false});
    let sync = "GET /api/channels/general/messages/sync?after=1";
    server.reply(history, "GET /api/channels/general/messages", page.clone());
    let mut ws = server.join(hub);
    server.reply(server.accept(), sync, journal.clone());
    let next = || channel_event(&client, &rx, Instant::now() + LIMIT);
    while !matches!(next(), Event::Status("Live")) {}
    let account = "GET /api/me/encryption";
    let prior = json!({"accountKey":null,"device":null,"backup":null,"recoveryVersion":1});
    let notify =
        || Message::text(r#"{"type":"event","name":"EncryptionAccountChanged","data":{}}"#);
    assert!(client.command(Command::Social(Op::Prepare)));
    server.reply(server.accept(), account, prior.clone());
    assert!(matches!(next(), Event::Social(View::Prepared(Some(_)))));
    // An echo must leave the pending recovery code alone.
    ws.send(notify()).unwrap();
    server.reply(server.accept(), account, prior.clone());
    assert!(client.command(Command::Social(Op::Prepare)));
    server.reply(server.accept(), account, prior.clone());
    assert!(matches!(next(), Event::Social(View::Prepared(Some(_)))));
    // Stalling this request must not keep an obsolete code on screen.
    ws.send(notify()).unwrap();
    let pending = server.accept();
    let mut line = String::new();
    BufReader::new(&pending).read_line(&mut line).unwrap();
    assert_eq!(line, "GET /api/me/encryption HTTP/1.1\r\n");
    // It is still unanswered when the word comes, and the wait for it ends
    // well before the 15 s after which the request would fail by itself.
    let before = Instant::now() + Duration::from_secs(10);
    assert!(matches!(
        channel_event(&client, &rx, before),
        Event::Social(View::AccountChanged)
    ));
    drop(pending);

    // The social snapshot's debounce expires during the stalled GET.
    // Finish it before disconnect cancels its request. Request a refresh
    // explicitly in case a slow test run already consumed the first one.
    ws.send(Message::text(
        r#"{"type":"event","name":"SocialChanged","data":{}}"#,
    ))
    .unwrap();
    server.reply(
        server.accept_foreground("GET /api/social"),
        "GET /api/social",
        json!({"friends":[],"requests":[],"blocked":[],"conversations":[]}),
    );
    drop(ws);
    assert!(matches!(next(), Event::Status("Reconnecting")));
    assert!(client.command(Command::Social(Op::Prepare)));
    let _socket = server.join(server.accept());
    reply_bootstrap(&server);
    let replaced = json!({"accountKey":{"keyId":"replaced"},"recoveryVersion":2});
    server.reply(server.accept(), account, replaced.clone());
    // As the web's ensureDevice, an account with keys registers this
    // session; a full device list leaves it unregistered.
    let devices = "POST /api/me/encryption/devices";
    let full = json!({"code":"device-limit"});
    server.answer(server.accept(), devices, "409 Conflict", Some(full));
    server.reply(server.accept(), "GET /api/channels/general/messages", page);
    server.reply(server.accept(), sync, journal);
    // The lost connection itself changed nothing. The account read after it
    // did, and is said once, before the client counts as connected.
    let mut changed = 0;
    loop {
        match next() {
            Event::Status("Live") => break,
            Event::Social(View::AccountChanged) => changed += 1,
            Event::ChannelLayout { .. } | Event::Status(_) | Event::Snapshot { .. } => {}
            other => panic!("unexpected {other:?}"),
        }
    }
    assert_eq!(changed, 1);
    // What was asked for meanwhile goes on then, with the account as it is.
    server.reply(server.accept(), account, replaced);
    while !matches!(next(), Event::Social(View::Prepared(None))) {}
}

#[test]
fn what_the_icon_counts_is_asked_for_after_a_burst_and_again_on_request() {
    let server = Server::new();
    let (client, rx) = server.client(None);
    let worker = std::thread::spawn(move || {
        let (history, hub) = bootstrap(&server);
        server.reply(
            history,
            "GET /api/channels/general/messages",
            json!({"messages":[],"syncCursor":"1","nextCursor":null}),
        );
        let mut ws = server.join(hub);
        server.reply(
            server.accept(),
            "GET /api/channels/general/messages/sync?after=1",
            json!({"changes":[],"nextCursor":"1","hasMore":false,"resetRequired":false}),
        );
        let count = |unread| {
            let path = "GET /api/me/app-badge";
            server.reply(
                server.accept_foreground(path),
                path,
                json!({"unread":unread}),
            );
        };
        count(0);
        for (name, data) in [
            (
                "NotificationInboxChanged",
                json!({"serverId":"other","sequence":4}),
            ),
            ("SocialChanged", json!({})),
            (
                "ChannelReadChanged",
                json!({"channelId":"elsewhere","serverId":"other"}),
            ),
        ] {
            let frame = json!({"type":"event","name":name,"data":data}).to_string();
            ws.send(Message::text(frame)).unwrap();
        }
        count(120);
        count(3);
        // The socket stays live until the last answer is consumed.
        let call: Value = serde_json::from_str(ws.read().unwrap().to_text().unwrap()).unwrap();
        assert_eq!(call["method"], "SendTyping");
    });
    let deadline = Instant::now() + LIMIT;
    let mut counts = vec![];
    loop {
        match channel_event(&client, &rx, deadline) {
            Event::Badge(badge) => {
                assert!(badge.asked <= Instant::now());
                // A count asked for before the hub joined may come twice.
                if counts.last() != Some(&badge.unread) {
                    counts.push(badge.unread);
                }
                match badge.unread {
                    120 => assert!(client.command(Command::Badge)),
                    3 => {
                        assert!(client.command(Command::Typing("general".into(), Instant::now())));
                        break;
                    }
                    _ => {}
                }
            }
            Event::Status(_)
            | Event::Entry(_)
            | Event::Bootstrap { .. }
            | Event::Snapshot { .. } => {}
            other => panic!("unexpected event {other:?}"),
        }
    }
    worker.join().unwrap();
    assert_eq!(counts, [0, 120, 3]);
}

#[test]
fn an_inbox_entry_is_named_at_once_and_read_on_its_own_server() {
    use stellarr_client::{
        attention::{Entry, Happening, News},
        live::{Page, Read as LiveRead, Target},
    };
    let server = Server::new();
    let (client, rx) = server.client(None);
    let worker = std::thread::spawn(move || {
        let (history, hub) = bootstrap(&server);
        server.reply(
            history,
            "GET /api/channels/general/messages",
            json!({"messages":[],"syncCursor":"1","nextCursor":null}),
        );
        let mut ws = server.join(hub);
        server.reply(
            server.accept(),
            "GET /api/channels/general/messages/sync?after=1",
            json!({"changes":[],"nextCursor":"1","hasMore":false,"resetRequired":false}),
        );
        for data in [
            json!({"serverId":"other","sequence":null,"global":false}),
            json!({"serverId":"other","sequence":41,"global":false}),
        ] {
            let frame = json!({"type":"event","name":"NotificationInboxChanged","data":data});
            ws.send(Message::text(frame.to_string())).unwrap();
        }
        let path = "GET /api/notifications?beforeSequence=42&limit=1";
        let entry = json!({"unreadCount":1,"items":[{
            "id":"n","sequence":41,"title":"Private","body":"Private","readAt":null,
            "source":{"packageId":"stellarr.events","moduleId":"reminder"},
            "target":{"type":"event","serverId":"other","eventId":"meeting"}
        }]});
        let asked = server.accept_foreground(path);
        server.answer_on("other", asked, path, "200 OK", Some(entry));
        // The socket stays live until the answer is consumed.
        let call: Value = serde_json::from_str(ws.read().unwrap().to_text().unwrap()).unwrap();
        assert_eq!(call["method"], "SendTyping");
    });
    let deadline = Instant::now() + LIMIT;
    let mut named = vec![];
    loop {
        match channel_event(&client, &rx, deadline) {
            Event::Entry(entry) => {
                let read = LiveRead {
                    user: "user".into(),
                    server: entry.server.clone(),
                    channel: String::new(),
                    nonce: String::new(),
                    target: Target::Entry(entry.sequence),
                };
                named.push(entry);
                assert!(client.command(Command::Refresh(vec![read])));
            }
            Event::Refreshed(pair) => {
                let Page::News(news) = pair.1.unwrap() else {
                    panic!("unexpected view")
                };
                let reminder = News::Event(Happening::Reminder, "meeting".into());
                assert_eq!(news, Some(reminder));
                assert!(client.command(Command::Typing("general".into(), Instant::now())));
                break;
            }
            Event::Status(_) | Event::Bootstrap { .. } | Event::Snapshot { .. } => {}
            other => panic!("unexpected event {other:?}"),
        }
    }
    worker.join().unwrap();
    let entry = Entry {
        server: "other".into(),
        sequence: 41,
    };
    assert_eq!(named, [entry]);
}

#[test]
fn live_views_coalesce_hub_bursts_without_crossing_identity_or_replaying_mutations() {
    use stellarr_client::{
        chat_ops::{
            admin::{
                Panel,
                commands::{Interaction, Outcome},
            },
            agenda::View,
        },
        live::{Heard, Page, Read as LiveRead, Target},
    };
    let server = Server::new();
    let (client, rx) = server.client(None);
    let worker = std::thread::spawn(move || {
        let (history, hub) = bootstrap(&server);
        server.reply(
            history,
            "GET /api/channels/general/messages",
            json!({"messages":[message("1")],"syncCursor":"1","nextCursor":null}),
        );
        let mut ws = server.join(hub);
        server.reply(
            server.accept(),
            "GET /api/channels/general/messages/sync?after=1",
            json!({"changes":[],"nextCursor":"1","hasMore":false,"resetRequired":false}),
        );
        for (name, data) in [
            (
                "NotificationInboxChanged",
                json!({"serverId":"other","global":true}),
            ),
            (
                "ScheduledMessageChanged",
                json!({"id":"m","content":"private","state":"pending","sendAt":"2030-01-01T10:00:00Z","target":{"kind":"conversation","conversationId":"dm"}}),
            ),
            ("ScheduledMessageRemoved", json!({"id":"old","sent":false})),
            ("ChannelCommandsChanged", json!({"serverId":"srv"})),
            (
                "CommandFinished",
                json!({"channelId":"other","interactionId":"abc","outcome":"declined","messageId":null,"reason":"Za późno"}),
            ),
            (
                "EventSignupChanged",
                json!({"eventId":"meeting","occurrenceId":"before"}),
            ),
            ("EventChanged", json!({"id":"meeting","serverId":"srv"})),
            ("EmojiChanged", json!({})),
        ] {
            let frame = json!({"type":"event","name":name,"data":data}).to_string();
            for _ in 0..3 {
                ws.send(Message::text(frame.clone())).unwrap();
            }
        }
        let scheduled = |id: &str, room: &str| json!({"id":id,"content":"private","state":"pending","sendAt":"2030-01-01T10:00:00Z","target":{"kind":"conversation","conversationId":room}});
        for (path, value) in [
            (
                "GET /api/notifications?beforeSequence=25",
                json!({"unreadCount":7,"items":[]}),
            ),
            (
                "GET /api/scheduled",
                json!([scheduled("mine", "dm"), scheduled("theirs", "another")]),
            ),
            ("GET /api/channels/general/commands", json!({"commands":[]})),
            ("GET /api/events", json!([])),
            ("GET /api/emoji", json!([{"shortcode":":wave:"}])),
        ] {
            server.reply(server.accept_foreground(path), path, value);
        }
        // The socket stays live until the last response is consumed.
        let call: Value = serde_json::from_str(ws.read().unwrap().to_text().unwrap()).unwrap();
        assert_eq!(call["method"], "SendTyping");
        ws.send(Message::text(
            json!({"type":"event","name":"SessionEnded","data":{}}).to_string(),
        ))
        .unwrap();
    });
    let deadline = Instant::now() + LIMIT;
    let mut count = 0;
    let mut changes = 0;
    let mut heard = vec![];
    let mut ended = vec![];
    let mut bots = 0;
    loop {
        match channel_event(&client, &rx, deadline) {
            Event::Changed(c) => {
                // The channel's bots are marked later, some time within the
                // five seconds in which the apps of all members ask.
                bots += usize::from(c.commands);
                if !c.events {
                    if count == 5 {
                        assert!(client.command(Command::Typing("general".into(), Instant::now())));
                    }
                    continue;
                }
                changes += 1;
                let read = |target| LiveRead {
                    user: "user".into(),
                    server: "srv".into(),
                    channel: "general".into(),
                    nonce: "menu".into(),
                    target,
                };
                let mut batch = vec![
                    LiveRead {
                        user: "other".into(),
                        ..read(Target::Events)
                    },
                    LiveRead {
                        server: "other".into(),
                        ..read(Target::Inbox(None))
                    },
                    LiveRead {
                        channel: "other".into(),
                        ..read(Target::Commands)
                    },
                ];
                for t in [
                    Target::Inbox(Some(25)),
                    Target::AccountQueue,
                    Target::Commands,
                    Target::Events,
                    Target::Emoji,
                ] {
                    // Scheduled messages came with their rows: the
                    // author's list is not marked, though it can still be read.
                    if t != Target::Commands {
                        assert_eq!(t.affected(c), t != Target::AccountQueue, "{t:?}");
                    }
                    batch.extend([read(t.clone()), read(t)]);
                }
                assert!(client.command(Command::Refresh(batch)));
            }
            Event::Refreshed(pair) => {
                match (count, pair.1.unwrap()) {
                    (0, Page::Agenda(View::Inbox(p))) => assert_eq!(p.unread_count, 7),
                    (1, Page::Agenda(View::AccountQueue(rows))) => {
                        let ids: Vec<_> = rows.iter().map(|r| r.id.as_str()).collect();
                        assert_eq!(ids, ["mine", "theirs"]);
                    }
                    (2, Page::Admin(Panel::Commands(offer))) => {
                        assert!(offer.commands.is_empty() && offer.bots.is_empty())
                    }
                    (3, Page::Agenda(View::Events(rows))) => assert!(rows.is_empty()),
                    (4, Page::Emoji(names)) => {
                        assert_eq!(names, [":wave:"]);
                        if bots == 1 {
                            assert!(
                                client.command(Command::Typing("general".into(), Instant::now()))
                            );
                        }
                    }
                    _ => panic!("unexpected view"),
                }
                count += 1;
            }
            Event::Scheduled(change) => heard.push(change),
            Event::Heard(command) => ended.push(command),
            Event::Ended(_) => break,
            Event::Status(_) | Event::Bootstrap { .. } | Event::Snapshot { .. } => {}
            other => panic!("unexpected event {other:?}"),
        }
    }
    worker.join().unwrap();
    assert_eq!((changes, count, bots), (1, 5, 1));
    // The end of a command comes as it is, in whichever channel it was given.
    let declined = Heard::Command(Interaction {
        id: "abc".into(),
        outcome: Outcome::Declined(Some("Za późno".into())),
    });
    assert_eq!(ended, vec![declined; 3]);
    // Every scheduled event reaches the app at once and in order, its row
    // with it; none is merged away.
    let heard: Vec<_> = heard
        .iter()
        .map(|q| {
            (
                matches!(q, stellarr_client::live::Queued::Changed(_)),
                q.id(),
            )
        })
        .collect();
    assert_eq!(
        heard,
        [
            (true, "m"),
            (true, "m"),
            (true, "m"),
            (false, "old"),
            (false, "old"),
            (false, "old")
        ]
    );
}

/// Whoever starts, joins, swaps or ends an activity on a voice channel, the
/// hub tells everyone who sees it, and the rail marks the channel at once: not
/// after the next connection, and whether or not the open room can be read.
#[test]
fn what_runs_on_a_voice_channel_is_told_as_it_changes() {
    use stellarr_client::chat_ops::activities::Running;
    let server = Server::new();
    let (client, rx) = server.client(None);
    let worker = std::thread::spawn(move || {
        server.reply(server.accept(), "POST /api/auth/login", json!({}));
        let text = |id: &str| json!({"kind":"text","id":id,"name":id});
        server.reply(
            server.accept(),
            "GET /api/bootstrap",
            json!({"user":{"id":"user","displayName":"Test"},"server":{"id":"srv","name":"Server"},
            "channels":[{"kind":"voice","id":"v","name":"Call"},text("general"),text("other")]}),
        );
        let (history, hub) = history_and_hub(&server);
        let page = json!({"messages":[message("1")],"syncCursor":"1","nextCursor":null});
        server.reply(history, "GET /api/channels/general/messages", page);
        let mut ws = server.join(hub);
        server.reply(
            server.accept(),
            "GET /api/channels/general/messages/sync?after=1",
            json!({"changes":[],"nextCursor":"1","hasMore":false,"resetRequired":false}),
        );
        let live = "GET /api/activities/live?server=srv";
        server.reply(server.accept_foreground(live), live, json!([]));
        let tell = |ws: &mut WebSocket<TcpStream>, inside: &[&str]| {
            let now = (!inside.is_empty()).then(|| {
                json!({"install":"orbita","name":"Orbita","icon":null,"host":inside[0],
                    "participants":inside,"seats":8})
            });
            let data = json!({"channelId":"v","activity":now});
            let frame = json!({"type":"event","name":"VoiceActivityChanged","data":data});
            ws.send(Message::text(frame.to_string())).unwrap();
        };
        // The reader starts it, somebody joins, and it ends.
        for inside in [&["user"][..], &["user", "maja"], &[]] {
            tell(&mut ws, inside);
        }
        // The room opened next can't be read for now.
        let call: Value = loop {
            let frame = ws.read().unwrap();
            if frame.is_text() {
                break serde_json::from_str(frame.to_text().unwrap()).unwrap();
            }
        };
        assert_eq!(call["args"], json!(["other"]));
        let refused = "503 Service Unavailable";
        let path = "GET /api/channels/other/messages";
        server.answer(server.accept(), path, refused, Some(json!({})));
        tell(&mut ws, &["maja"]);
        ws.send(Message::text(
            json!({"type":"event","name":"SessionEnded","data":{}}).to_string(),
        ))
        .unwrap();
    });
    let deadline = Instant::now() + LIMIT;
    let mut running = Running::new();
    // How many are inside, each time that changes.
    let mut told = vec![0];
    let mut moved = false;
    loop {
        rx.recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap();
        match client.try_recv().unwrap() {
            Event::Running(all) => running = all,
            Event::RunningChanged(channel, Some(live)) => {
                running.insert(channel, live);
            }
            Event::RunningChanged(channel, None) => {
                running.remove(&channel);
            }
            Event::Ended(_) => break,
            _ => continue,
        }
        let inside = running.get("v").map_or(0, |live| live.participants.len());
        if told.last() != Some(&inside) {
            told.push(inside);
        }
        if told == [0, 1, 2, 0] && !std::mem::replace(&mut moved, true) {
            assert!(client.command(Command::Select("other".into())));
        }
    }
    worker.join().unwrap();
    assert_eq!(told, [0, 1, 2, 0, 1]);
    assert_eq!(running["v"].host, "maja");
}

#[test]
fn server_icon_updates_follow_known_memberships_and_local_asset_paths() {
    let server = Server::new();
    let (client, rx) = server.client(None);
    let (history, hub) = bootstrap(&server);
    server.reply(
        history,
        "GET /api/channels/general/messages",
        json!({"messages":[message("1")],"syncCursor":"1","nextCursor":null}),
    );
    let mut ws = server.join(hub);
    server.reply(
        server.accept(),
        "GET /api/channels/general/messages/sync?after=1",
        json!({"changes":[],"nextCursor":"1","hasMore":false,"resetRequired":false}),
    );
    let deadline = Instant::now() + LIMIT;
    let next = || channel_event(&client, &rx, deadline);
    while !matches!(next(), Event::Status("Live")) {}
    let update = |id: &str, icon: Option<&str>| {
        Message::text(json!({"type":"event","name":"ServerUpdated","data":{"id":id,"name":"Studio","iconUrl":icon}}).to_string())
    };
    ws.send(update("unknown", Some("/assets/other"))).unwrap();
    ws.send(update("srv", Some("/assets/../bad"))).unwrap();
    ws.send(update("srv", Some("/assets/tile"))).unwrap();
    let mut reader = BufReader::new(server.accept());
    let mut headers = String::new();
    while reader.read_line(&mut headers).unwrap() > 0 && !headers.ends_with("\r\n\r\n") {}
    assert!(headers.starts_with("GET /assets/tile HTTP/1.1\r\n"));
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(7, 3)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let mut stream = reader.into_inner();
    write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",png.get_ref().len()).unwrap();
    stream.write_all(png.get_ref()).unwrap();
    let mut updated = false;
    loop {
        match next() {
            Event::ServerUpdated(info) => {
                assert_eq!(info.id, "srv");
                updated = info.icon_url.as_deref() == Some("/assets/tile");
            }
            Event::Image(path, 64, 64, rgba) => {
                assert_eq!(path, "/assets/tile");
                assert_eq!(rgba.len(), 64 * 64 * 4);
                break;
            }
            _ => {}
        }
    }
    assert!(updated);
    ws.send(update("srv", None)).unwrap();
    while !matches!(next(),Event::ServerUpdated(info) if info.icon_url.is_none()) {}
    assert!(client.command(Command::Logout));
    server.reply(server.accept(), "POST /api/auth/logout", json!({}));
}

#[test]
fn the_directory_loads_the_pictures_of_listed_servers() {
    use stellarr_client::chat_ops::{
        Op, ResultView,
        servers::{Request, View},
    };
    let server = Server::new();
    let (client, rx) = server.client(None);
    let (history, hub) = bootstrap(&server);
    server.reply(
        history,
        "GET /api/channels/general/messages",
        json!({"messages":[message("1")],"syncCursor":"1","nextCursor":null}),
    );
    let _ws = server.join(hub);
    server.reply(
        server.accept(),
        "GET /api/channels/general/messages/sync?after=1",
        json!({"changes":[],"nextCursor":"1","hasMore":false,"resetRequired":false}),
    );
    let deadline = Instant::now() + LIMIT;
    let next = || channel_event(&client, &rx, deadline);
    while !matches!(next(), Event::Status("Live")) {}
    assert!(client.command(Command::Chat(
        "general".into(),
        Op::Servers(Request::Discover)
    )));
    // Only a local asset path is followed; a server without one keeps its
    // initials.
    server.reply(
        server.accept(),
        "GET /api/servers/discover",
        json!([
            {"id":"bare","name":"Bez obrazka"},
            {"id":"far","name":"Daleko","iconUrl":"https://example.invalid/icon.png"},
            {"id":"garden","name":"Ogród","iconUrl":"/assets/garden"}
        ]),
    );
    let mut reader = BufReader::new(server.accept());
    let mut headers = String::new();
    while reader.read_line(&mut headers).unwrap() > 0 && !headers.ends_with("\r\n\r\n") {}
    assert!(headers.starts_with("GET /assets/garden HTTP/1.1\r\n"));
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(5, 5)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let mut stream = reader.into_inner();
    write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",png.get_ref().len()).unwrap();
    stream.write_all(png.get_ref()).unwrap();
    let (mut listed, mut loaded) = (false, false);
    while !(listed && loaded) {
        match next() {
            Event::Chat(_, ResultView::Servers(View::Public(list))) => {
                listed = list.len() == 3;
            }
            Event::Image(path, 64, 64, _) => {
                assert_eq!(path, "/assets/garden");
                loaded = true;
            }
            _ => {}
        }
    }
    assert!(client.command(Command::Logout));
    server.reply(server.accept(), "POST /api/auth/logout", json!({}));
}

#[test]
fn a_named_sound_comes_back_measured_and_a_lost_one_empty() {
    let server = Server::new();
    let (client, rx) = server.client(None);
    let (history, hub) = bootstrap(&server);
    let deadline = Instant::now() + LIMIT;
    let sounds = loop {
        rx.recv_timeout(LIMIT).unwrap();
        if let Event::Wants(_, sounds, ..) = client.try_recv().unwrap() {
            break sounds;
        }
    };
    server.reply(
        history,
        "GET /api/channels/general/messages",
        json!({"messages":[message("1")],"syncCursor":"1","nextCursor":null}),
    );
    let _ws = server.join(hub);
    server.reply(
        server.accept(),
        "GET /api/channels/general/messages/sync?after=1",
        json!({"changes":[],"nextCursor":"1","hasMore":false,"resetRequired":false}),
    );
    let next = || channel_event(&client, &rx, deadline);
    while !matches!(next(), Event::Status("Live")) {}
    sounds.set(vec!["sound".into()]);
    let mut reader = BufReader::new(server.accept());
    let mut headers = String::new();
    while reader.read_line(&mut headers).unwrap() > 0 && !headers.ends_with("\r\n\r\n") {}
    assert!(headers.starts_with("GET /assets/sound HTTP/1.1\r\n"));
    // A tenth of a second, mono at 8 kHz, its second half silent.
    let mut wav = b"RIFF\x64\x06\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
    wav.extend_from_slice(b"\x40\x1f\0\0\x80\x3e\0\0\x02\0\x10\0data\x40\x06\0\0");
    wav.extend((0..800).flat_map(|i| if i < 400 { [0, 0x40] } else { [0, 0] }));
    let mut stream = reader.into_inner();
    let length = wav.len();
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    stream.write_all(&wav).unwrap();
    let measured = || loop {
        if let Event::Wave(file, wave) = next() {
            break (file, wave);
        }
    };
    let (file, wave) = measured();
    let wave = wave.unwrap();
    assert_eq!((file.as_str(), wave.seconds), ("sound", 0.1));
    assert!(wave.peaks[0] > 0.99 && wave.peaks[55] == 0.);
    sounds.set(vec!["gone".into()]);
    let gone = server.accept();
    server.answer(gone, "GET /assets/gone", "404 Not Found", Some(json!({})));
    assert_eq!(measured(), ("gone".into(), None));
    assert!(client.command(Command::Logout));
    server.reply(server.accept(), "POST /api/auth/logout", json!({}));
}

#[test]
fn a_face_comes_at_the_side_it_was_asked_for_and_a_lost_one_holds_up_none() {
    let server = Server::new();
    let (client, rx) = server.client(None);
    let (history, hub) = bootstrap(&server);
    let deadline = Instant::now() + LIMIT;
    let faces = loop {
        rx.recv_timeout(LIMIT).unwrap();
        if let Event::Wants(_, _, faces, _) = client.try_recv().unwrap() {
            break faces;
        }
    };
    server.reply(
        history,
        "GET /api/channels/general/messages",
        json!({"messages":[message("1")],"syncCursor":"1","nextCursor":null}),
    );
    let _ws = server.join(hub);
    server.reply(
        server.accept(),
        "GET /api/channels/general/messages/sync?after=1",
        json!({"changes":[],"nextCursor":"1","hasMore":false,"resetRequired":false}),
    );
    let next = || channel_event(&client, &rx, deadline);
    while !matches!(next(), Event::Status("Live")) {}
    // A path that is not this server's is never followed.
    faces.ask("https://example.invalid/face.png", 128);
    faces.ask("/assets/gone", 128);
    let gone = server.accept();
    server.answer(gone, "GET /assets/gone", "404 Not Found", Some(json!({})));
    faces.ask("/assets/mira", 256);
    let mut reader = BufReader::new(server.accept());
    let mut headers = String::new();
    while reader.read_line(&mut headers).unwrap() > 0 && !headers.ends_with("\r\n\r\n") {}
    assert!(headers.starts_with("GET /assets/mira HTTP/1.1\r\n"));
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(500, 400)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let mut stream = reader.into_inner();
    write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",png.get_ref().len()).unwrap();
    stream.write_all(png.get_ref()).unwrap();
    let (path, side, rgba) = loop {
        if let Event::Face(path, side, rgba) = next() {
            break (path, side, rgba);
        }
    };
    assert_eq!((path.as_str(), side), ("/assets/mira", 256));
    assert!(rgba == [0, 0, 0, 255].repeat(256 * 256));
    assert!(client.command(Command::Logout));
    server.reply(server.accept(), "POST /api/auth/logout", json!({}));
}

#[test]
fn paired_preferences_save_in_one_request_and_both_must_stick() {
    use stellarr_client::chat_ops::{
        Op, ResultView,
        admin::{Panel, Request},
    };
    let server = Server::new();
    let (client, rx) = server.client(None);
    let (history, hub) = bootstrap(&server);
    server.reply(
        history,
        "GET /api/channels/general/messages",
        json!({"messages":[message("1")],"syncCursor":"1","nextCursor":null}),
    );
    let _ws = server.join(hub);
    server.reply(
        server.accept(),
        "GET /api/channels/general/messages/sync?after=1",
        json!({"changes":[],"nextCursor":"1","hasMore":false,"resetRequired":false}),
    );
    let deadline = Instant::now() + LIMIT;
    let next = || channel_event(&client, &rx, deadline);
    while !matches!(next(), Event::Status("Live")) {}
    server.settle_account();
    let pair = || {
        Command::Chat(
            "general".into(),
            Op::Admin(Request::Preferences(vec![
                ("messageSound", true),
                ("mentionsOnly", false),
            ])),
        )
    };
    // An answer that kept one old value is not taken as saved.
    assert!(client.command(pair()));
    let body = server.reply(
        server.accept(),
        "PATCH /api/me/preferences",
        json!({"messageSound":true,"mentionsOnly":true}),
    );
    assert_eq!(body, json!({"messageSound":true,"mentionsOnly":false}));
    loop {
        match next() {
            Event::Chat(_, ResultView::Error(_)) => break,
            Event::Chat(_, ResultView::Admin(_)) => panic!("a refused pair was taken as saved"),
            _ => {}
        }
    }
    // Both switches travel in one request, and the account is read back.
    assert!(client.command(pair()));
    let body = server.reply(
        server.accept(),
        "PATCH /api/me/preferences",
        json!({"messageSound":true,"mentionsOnly":false,"callRingtone":true}),
    );
    assert_eq!(body, json!({"messageSound":true,"mentionsOnly":false}));
    server.reply(
        server.accept_foreground("GET /api/me"),
        "GET /api/me",
        json!({"id":"user","displayName":"Ada","username":"ada","customStatus":"","bio":"",
            "pronouns":"","preferences":{"messageSound":true,"mentionsOnly":false}}),
    );
    loop {
        if let Event::Chat(_, ResultView::Admin(Panel::Account(a))) = next() {
            assert_eq!(a.preferences.get("messageSound"), Some(&true));
            assert_eq!(a.preferences.get("mentionsOnly"), Some(&false));
            break;
        }
    }
    assert!(client.command(Command::Logout));
    server.reply(server.accept(), "POST /api/auth/logout", json!({}));
}

#[test]
fn profile_save_omits_an_unshown_status_and_loads_the_banner() {
    use stellarr_client::chat_ops::{
        Op, ResultView,
        admin::{Panel, Request},
    };
    let server = Server::new();
    let (client, rx) = server.client(None);
    let (history, hub) = bootstrap(&server);
    server.reply(
        history,
        "GET /api/channels/general/messages",
        json!({"messages":[message("1")],"syncCursor":"1","nextCursor":null}),
    );
    let _ws = server.join(hub);
    server.reply(
        server.accept(),
        "GET /api/channels/general/messages/sync?after=1",
        json!({"changes":[],"nextCursor":"1","hasMore":false,"resetRequired":false}),
    );
    let deadline = Instant::now() + LIMIT;
    let next = || channel_event(&client, &rx, deadline);
    while !matches!(next(), Event::Status("Live")) {}
    assert!(client.command(Command::Chat(
        "general".into(),
        Op::Admin(Request::Profile {
            display_name: "Ada".into(),
            status: None,
            bio: "Nocne spacery".into(),
            pronouns: "ona/jej".into(),
        })
    )));
    let body = server.reply(
        server.accept(),
        "PATCH /api/me",
        json!({"id":"user","displayName":"Ada","username":"ada","customStatus":"W pracy",
            "bio":"Nocne spacery","pronouns":"ona/jej","bannerUrl":"/assets/banner","preferences":{}}),
    );
    // A status set on another device while this form was open survives.
    assert_eq!(
        body,
        json!({"displayName":"Ada","bio":"Nocne spacery","pronouns":"ona/jej"})
    );
    let mut reader = BufReader::new(server.accept());
    let mut headers = String::new();
    while reader.read_line(&mut headers).unwrap() > 0 && !headers.ends_with("\r\n\r\n") {}
    assert!(headers.starts_with("GET /assets/banner HTTP/1.1\r\n"));
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(12, 4)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let mut stream = reader.into_inner();
    write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",png.get_ref().len()).unwrap();
    stream.write_all(png.get_ref()).unwrap();
    let (mut saved, mut banner) = (false, false);
    while !(saved && banner) {
        match next() {
            Event::Chat(_, ResultView::Admin(Panel::UpdatedProfile(a))) => {
                assert_eq!(
                    (a.username.as_str(), a.custom_status.as_str()),
                    ("ada", "W pracy")
                );
                saved = true;
            }
            Event::Image(path, ..) => {
                assert_eq!(path, "/assets/banner");
                banner = true;
            }
            _ => {}
        }
    }
    assert!(client.command(Command::Logout));
    server.reply(server.accept(), "POST /api/auth/logout", json!({}));
}

#[test]
fn social_list_keeps_the_last_message_for_the_messages_rail() {
    let user = |id: &str| {
        json!({
            "id": id, "username": id, "displayName": id, "avatarColor": "#888",
            "presence": "online", "avatarUrl": null, "bannerUrl": null,
            "customStatus": null, "bio": null, "pronouns": null, "origin": null
        })
    };
    // The shape the API writes for `GET /api/social`.
    let list: stellarr_client::social::State = serde_json::from_value(json!({
        "friends": [], "requests": [], "blocked": [],
        "conversations": [
            {
                "id": "dm1", "peer": user("maja"), "unread": 2,
                "updatedAt": "2026-12-21T10:00:00Z",
                "encryption": {"state": "off", "requestedById": null,
                    "enabledAt": null, "currentEpochId": null},
                "lastMessage": {
                    "id": "m1", "channelId": "dm1", "author": user("maja"),
                    "content": "do zobaczenia", "createdAt": "2026-12-21T10:00:00Z",
                    "attachments": [], "embeds": [], "editedAt": null, "pinnedAt": null,
                    "replyTo": null, "reactions": null, "poll": null,
                    "encrypted": null, "system": null
                }
            },
            {
                "id": "dm2", "peer": user("leon"), "unread": 0,
                "updatedAt": "2026-12-20T10:00:00Z",
                "encryption": {"state": "off", "requestedById": null,
                    "enabledAt": null, "currentEpochId": null},
                "lastMessage": null
            }
        ]
    }))
    .unwrap();
    let last = list.conversations[0].last_message.as_ref().unwrap();
    assert_eq!(
        (
            last.content.as_str(),
            last.created_at.as_str(),
            last.author.id.as_str()
        ),
        ("do zobaczenia", "2026-12-21T10:00:00Z", "maja")
    );
    assert!(list.conversations[1].last_message.is_none());
}

#[path = "support/reconnect.rs"]
mod reconnect;
