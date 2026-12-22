//! The web's "keep me signed in" through the public client, against a
//! stand-in instance over real HTTP and WebSocket connections: a kept session
//! opens the next run, one not kept asks again, and signing out, the hub
//! closing with 4401 or the server refusing a kept session deletes it. The
//! drafts written in a session last as long as it does.
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
use stellarr_client::{
    Access, Client, Command, Credentials, Event, Recovery, Shut, Stop,
    drafts::{self, Draft, News, Place},
};
use tokio_tungstenite::tungstenite::{
    Message, WebSocket, accept_hdr,
    handshake::server::{Request, Response},
    protocol::{CloseFrame, frame::coding::CloseCode},
};

const LIMIT: Duration = Duration::from_secs(8);
const SESSION: &str = "stellarr-dev-session=secret";
const OK: &str = "200 OK";

struct Asked {
    stream: TcpStream,
    line: String,
    cookie: Option<String>,
    body: Value,
}

struct Stand {
    socket: TcpListener,
    origin: String,
}

impl Stand {
    fn new() -> Self {
        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
        socket.set_nonblocking(true).unwrap();
        let origin = format!("http://{}", socket.local_addr().unwrap());
        Self { socket, origin }
    }

    /// One run of the app, as the sign-in page starts it.
    fn run(&self, access: Access, keep: bool) -> (Client, mpsc::Receiver<()>) {
        let (tx, rx) = mpsc::channel();
        let client = Client::connect_kept(
            Credentials {
                origin: self.origin.clone(),
                server_id: Some("srv".into()),
                username: "test".into(),
                password: "dummy".into(),
                cache_dir: None,
            },
            access,
            keep,
            move || {
                let _ = tx.send(());
            },
        )
        .unwrap();
        (client, rx)
    }

    /// The next request, but for a hub upgrade, which is left unread. None
    /// once `stop` is set, or for a connection closed before it asked.
    fn next(&self, stop: &AtomicBool) -> Option<Asked> {
        let stream = loop {
            match self.socket.accept() {
                Ok((stream, _)) => break stream,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    if stop.load(Ordering::SeqCst) {
                        return None;
                    }
                    std::thread::sleep(Duration::from_millis(2));
                }
                Err(e) => panic!("{e}"),
            }
        };
        stream.set_nonblocking(false).unwrap();
        stream.set_read_timeout(Some(LIMIT)).unwrap();
        let mut start = [0; 9];
        let deadline = Instant::now() + LIMIT;
        loop {
            match stream.peek(&mut start) {
                Ok(n) if n == start.len() => break,
                Ok(0) | Err(_) => return Some(Asked::gone(stream)),
                Ok(_) => {
                    assert!(Instant::now() < deadline);
                    std::thread::yield_now();
                }
            }
        }
        if start == *b"GET /hubs" {
            return Some(Asked {
                stream,
                line: "GET /hubs".into(),
                cookie: None,
                body: Value::Null,
            });
        }
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        let (mut cookie, mut length) = (None, 0);
        if reader.read_line(&mut line).is_err() {
            return Some(Asked::gone(reader.into_inner()));
        }
        loop {
            let mut header = String::new();
            if reader.read_line(&mut header).unwrap_or(0) == 0 {
                return Some(Asked::gone(reader.into_inner()));
            }
            if header == "\r\n" {
                break;
            }
            let (name, value) = header.split_once(':').unwrap();
            match name.to_ascii_lowercase().as_str() {
                "cookie" => cookie = Some(value.trim().to_owned()),
                "content-length" => length = value.trim().parse().unwrap(),
                _ => {}
            }
        }
        let mut body = vec![0; length];
        if reader.read_exact(&mut body).is_err() {
            return Some(Asked::gone(reader.into_inner()));
        }
        let line = line.trim_end().trim_end_matches(" HTTP/1.1").to_owned();
        Some(Asked {
            stream: reader.into_inner(),
            line,
            cookie,
            body: serde_json::from_slice(&body).unwrap_or(Value::Null),
        })
    }
}

impl Asked {
    /// A connection a run that ended left behind.
    fn gone(stream: TcpStream) -> Self {
        Self {
            stream,
            line: String::new(),
            cookie: None,
            body: Value::Null,
        }
    }
}

fn answer(stream: TcpStream, status: &str, cookie: &str, data: &Value) {
    let data = data.to_string();
    let _ = write!(
        &stream,
        "HTTP/1.1 {status}\r\n{cookie}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{data}",
        data.len()
    );
}

/// What a signed-in run asks besides its own steps, answered as an empty
/// account would be.
fn background(line: &str) -> Option<Value> {
    Some(match line {
        "GET /api/emoji" => json!([]),
        "GET /api/social" => json!({"friends":[],"requests":[],"blocked":[],"conversations":[]}),
        "GET /api/me" => json!({"id":"user","preferences":{"joinLeaveSound":true}}),
        "GET /api/me/settings" | "GET /api/config/gifs" => json!({"voice":{"soundboardVolume":72}}),
        _ => return None,
    })
}

/// What the sign-in page asks an instance it knows nothing of.
fn facts(line: &str) -> Option<Value> {
    Some(match line {
        "GET /.well-known/stellarr/client" => json!({"product":"stellarr","instanceName":"Test"}),
        "GET /api/auth/registration" => json!({"setupRequired":false}),
        "GET /api/auth/oidc" | "GET /api/auth/passkey" => json!({}),
        _ => return None,
    })
}

/// How a run was served.
#[derive(Default)]
struct Served {
    /// The sign-in's body, when one was sent.
    login: Option<Value>,
    /// The session the bootstrap was asked with.
    bootstrap: Option<Option<String>>,
    /// What it was asked for the sign-in page. A session asks for the first
    /// of it too, on its own.
    facts: usize,
    logout: bool,
    hubs: Vec<WebSocket<TcpStream>>,
}

/// Serves the stand-in instance until `stop`, with `opening` for the status
/// of the app's first read. Requests a run that ended left
/// behind are answered alike, or dropped when they never got asked.
fn serve(stand: &Stand, opening: &str, stop: &AtomicBool) -> Served {
    let mut served = Served::default();
    let mut joining = Vec::new();
    while let Some(asked) = stand.next(stop) {
        let line = asked.line.as_str();
        if line.is_empty() {
            continue;
        }
        if line == "GET /hubs" {
            let origin = stand.origin.clone();
            joining.push(std::thread::spawn(move || join(&origin, asked.stream)));
        } else if let Some(data) = facts(line) {
            assert_eq!(asked.cookie, None, "{line} asked with a session");
            served.facts += usize::from(line.starts_with("GET /api/auth/"));
            answer(asked.stream, "200 OK", "", &data);
        } else if let Some(data) = background(line) {
            answer(asked.stream, "200 OK", "", &data);
        } else if line == "POST /api/auth/login" {
            served.login = Some(asked.body);
            let cookie = format!("Set-Cookie: {SESSION}; path=/; httponly\r\n");
            answer(asked.stream, "200 OK", &cookie, &json!({}));
        } else if line == "GET /api/bootstrap" {
            served.bootstrap = Some(asked.cookie);
            if opening != OK {
                answer(asked.stream, opening, "", &json!({}));
            } else {
                answer(
                    asked.stream,
                    "200 OK",
                    "",
                    &json!({
                        "user":{"id":"user","displayName":"Test"},"server":{"id":"srv","name":"Server"},
                        "channels":[{"kind":"text","id":"general","name":"General"}]
                    }),
                );
            }
        } else if line == "GET /api/channels/general/messages" {
            answer(
                asked.stream,
                "200 OK",
                "",
                &json!({"messages":[],"syncCursor":"1","nextCursor":null}),
            );
        } else if line.starts_with("GET /api/channels/general/messages/sync") {
            answer(
                asked.stream,
                "200 OK",
                "",
                &json!({"changes":[],"nextCursor":"1","hasMore":false,"resetRequired":false}),
            );
        } else if line == "POST /api/auth/logout" {
            served.logout = true;
            answer(asked.stream, "200 OK", "", &json!({}));
        } else {
            answer(asked.stream, "404 Not Found", "", &json!({}));
        }
    }
    served.hubs = joining
        .into_iter()
        .filter_map(|j| j.join().unwrap())
        .collect();
    served
}

/// Takes a hub connection through the handshake and the channel join.
fn join(origin: &str, socket: TcpStream) -> Option<WebSocket<TcpStream>> {
    let mut ws = accept_hdr(socket, |request: &Request, mut response: Response| {
        assert_eq!(request.headers()["origin"], origin);
        assert_eq!(request.headers()["cookie"], SESSION);
        response
            .headers_mut()
            .insert("sec-websocket-protocol", "stellarr.v1".parse().unwrap());
        Ok(response)
    })
    .ok()?;
    ws.send(Message::text(r#"{"type":"ready"}"#)).ok()?;
    let call: Value = serde_json::from_str(ws.read().ok()?.to_text().ok()?).ok()?;
    ws.send(Message::text(
        json!({"type":"result","id":call["id"],"value":null}).to_string(),
    ))
    .ok()?;
    Some(ws)
}

/// The events of a run until `until` matches one, which is returned.
fn until(client: &Client, rx: &mpsc::Receiver<()>, until: impl Fn(&Event) -> bool) -> Event {
    let deadline = Instant::now() + LIMIT;
    loop {
        while let Some(event) = client.try_recv() {
            if until(&event) {
                return event;
            }
            if let Event::Ended(e) = event {
                panic!("ended: {e}");
            }
        }
        rx.recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap();
    }
}

/// Serves `stand` while the run goes on to the event `to`.
fn served_until(
    stand: &Stand,
    opening: &str,
    client: &Client,
    rx: &mpsc::Receiver<()>,
    to: impl Fn(&Event) -> bool,
) -> (Event, Served) {
    let stop = AtomicBool::new(false);
    std::thread::scope(|s| {
        let server = s.spawn(|| serve(stand, opening, &stop));
        let event = until(client, rx, to);
        stop.store(true, Ordering::SeqCst);
        (event, server.join().unwrap())
    })
}

/// A run signed in with the password, live on the hub it returns.
fn signed_in(stand: &Stand, keep: bool) -> (Client, mpsc::Receiver<()>, Vec<WebSocket<TcpStream>>) {
    let (client, rx) = stand.run(Access::Password, keep);
    let (_, served) = served_until(stand, OK, &client, &rx, |e| {
        matches!(e, Event::Status("Live"))
    });
    assert_eq!(
        served.login,
        Some(json!({"username":"test","password":"dummy","keepSignedIn":keep}))
    );
    assert_eq!(served.hubs.len(), 1);
    (client, rx, served.hubs)
}

/// The next start of the app at this instance: true when it opens signed
/// in with the kept session, false when it asks again.
fn restart(stand: &Stand, refuse: bool) -> bool {
    let (client, rx) = stand.run(Access::Restore, false);
    let opening = if refuse { "401 Unauthorized" } else { OK };
    let (event, served) = served_until(stand, opening, &client, &rx, |e| {
        matches!(e, Event::Status("Live") | Event::Recovery(_))
    });
    assert!(served.login.is_none());
    match event {
        Event::Status("Live") => {
            assert_eq!(served.bootstrap, Some(Some(SESSION.into())));
            true
        }
        Event::Recovery(Recovery::Instance(facts)) => {
            assert_eq!(facts.name, "Test");
            assert_eq!(served.facts, 3);
            assert_eq!(served.bootstrap.is_some(), refuse);
            false
        }
        event => panic!("{event:?}"),
    }
}

/// One test at a time: a device has one session, and one keeper of drafts.
fn alone() -> MutexGuard<'static, ()> {
    static ALONE: Mutex<()> = Mutex::new(());
    ALONE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[test]
fn a_session_kept_by_choice_opens_the_next_run() {
    let _alone = alone();
    let stand = Stand::new();
    // Without the choice the next start asks again.
    drop(signed_in(&stand, false));
    assert!(!restart(&stand, false));
    // With it the next start opens with the session, and keeps it kept.
    drop(signed_in(&stand, true));
    assert!(restart(&stand, false));
    assert!(restart(&stand, false));
    // A session the server no longer takes is deleted: asked once, then not.
    assert!(!restart(&stand, true));
    assert!(!restart(&stand, false));
}

#[test]
fn signing_out_or_the_hub_ending_the_session_deletes_it() {
    let _alone = alone();
    let stand = Stand::new();
    let (client, rx, hubs) = signed_in(&stand, true);
    assert!(client.command(Command::Logout));
    let (event, served) = served_until(&stand, OK, &client, &rx, |e| matches!(e, Event::Ended(_)));
    assert!(matches!(event, Event::Ended("Wylogowano.")), "{event:?}");
    assert!(served.logout);
    drop((client, hubs));
    assert!(!restart(&stand, false));

    let (client, rx, mut hubs) = signed_in(&stand, true);
    hubs[0]
        .close(Some(CloseFrame {
            code: CloseCode::from(4401),
            reason: "".into(),
        }))
        .unwrap();
    let _ = hubs[0].flush();
    let (event, _) = served_until(&stand, OK, &client, &rx, |e| matches!(e, Event::Ended(_)));
    assert!(
        matches!(
            event,
            Event::Ended("Sesja wygasła. Zaloguj się ponownie, aby kontynuować.")
        ),
        "{event:?}"
    );
    drop((client, hubs));
    assert!(!restart(&stand, false));
}

#[test]
fn an_app_that_does_not_open_keeps_its_session_and_is_tried_again() {
    let _alone = alone();
    let stand = Stand::new();
    drop(signed_in(&stand, true));
    let (client, rx) = stand.run(Access::Restore, false);
    let stopped = |e: &Event| matches!(e, Event::Stopped(_));
    // Not one of these answers says the session is gone.
    for (status, why) in [
        ("503 Service Unavailable", Stop::Broken),
        ("404 Not Found", Stop::Missing),
        ("429 Too Many Requests", Stop::Limited),
    ] {
        let (event, served) = served_until(&stand, status, &client, &rx, stopped);
        assert!(
            matches!(event, Event::Stopped(s) if s == why),
            "{status}: {event:?}"
        );
        assert_eq!(served.facts, 0);
        assert!(client.command(Command::Reload));
    }
    let live = |e: &Event| matches!(e, Event::Status("Live"));
    let (_, served) = served_until(&stand, OK, &client, &rx, live);
    assert_eq!(served.bootstrap, Some(Some(SESSION.into())));
    drop((client, served));
    assert!(restart(&stand, false));
}

#[test]
fn an_account_shut_out_is_told_why_and_signs_out() {
    let _alone = alone();
    let stand = Stand::new();
    let signs_out = |client: Client, rx: mpsc::Receiver<()>| {
        assert!(client.command(Command::Logout));
        let ended = |e: &Event| matches!(e, Event::Ended(_));
        let (event, served) = served_until(&stand, OK, &client, &rx, ended);
        assert!(matches!(event, Event::Ended("Wylogowano.")), "{event:?}");
        assert!(served.logout);
        drop(client);
        assert!(!restart(&stand, false));
    };
    let stopped = |e: &Event| matches!(e, Event::Stopped(_) | Event::Ended(_));
    for (kind, why) in [("kicked", Shut::Kicked), ("banned", Shut::Banned)] {
        let (client, rx, mut hubs) = signed_in(&stand, true);
        // The server tells everyone first, the person included, which must
        // not hide the reason that follows.
        for (name, data) in [
            (
                "ServerMemberRemoved",
                json!({"serverId":"srv","userId":"user"}),
            ),
            ("ServerAccessRevoked", json!({"serverId":"srv","kind":kind})),
        ] {
            let event = json!({"type":"event","name":name,"data":data});
            hubs[0].send(Message::text(event.to_string())).unwrap();
        }
        let (event, _) = served_until(&stand, OK, &client, &rx, stopped);
        assert!(
            matches!(event, Event::Stopped(Stop::Shut(s)) if s == why),
            "{event:?}"
        );
        signs_out(client, rx);
    }
    // The server may say so only when the app opens the next time.
    drop(signed_in(&stand, true));
    let (client, rx) = stand.run(Access::Restore, false);
    let (event, _) = served_until(&stand, "403 Forbidden", &client, &rx, stopped);
    assert!(
        matches!(event, Event::Stopped(Stop::Shut(Shut::Access))),
        "{event:?}"
    );
    signs_out(client, rx);
}

/// The next word of the drafts' keeper.
fn heard() -> News {
    let deadline = Instant::now() + LIMIT;
    loop {
        if let Some(news) = drafts::news() {
            return news;
        }
        assert!(Instant::now() < deadline, "the keeper says nothing");
        std::thread::sleep(Duration::from_millis(2));
    }
}
/// The ticket of the sign-in that just happened and what is kept for it.
fn opened() -> (u64, Vec<String>) {
    let News::Kept {
        ticket,
        user,
        drafts,
    } = heard()
    else {
        panic!("not a sign-in")
    };
    assert_eq!(user, "user");
    let mut words: Vec<_> = drafts.iter().map(|(_, d)| d.text.to_string()).collect();
    words.sort();
    (ticket, words)
}
fn write(ticket: u64) {
    let place = |server: &str| Place::Channel {
        server: server.into(),
        channel: "general".into(),
        thread: None,
    };
    for (place, text) in [
        (place("srv"), "here"),
        (place("other"), "there"),
        (Place::Direct("dm".into()), "to you"),
    ] {
        let draft = Draft {
            text: text.to_owned().into(),
            ..Draft::default()
        };
        drafts::save(ticket, place, Some(draft));
    }
}

#[test]
fn drafts_last_as_long_as_the_session_they_were_written_in() {
    let _alone = alone();
    // What the other tests' sign-ins would have said went nowhere.
    drafts::start(|| {});
    let stand = Stand::new();
    let run = signed_in(&stand, true);
    let (ticket, none) = opened();
    assert!(none.is_empty());
    write(ticket);
    drop(run);
    // The session opens again, with everything written in it.
    assert!(restart(&stand, false));
    assert_eq!(opened().1, ["here", "there", "to you"]);
    // A server lost takes its own drafts, one not on screen too.
    let (client, rx, mut hubs) = signed_in(&stand, true);
    opened();
    let lost = json!({"type":"event","name":"ServerAccessRevoked","data":{"serverId":"other"}});
    hubs[0].send(Message::text(lost.to_string())).unwrap();
    assert!(matches!(heard(), News::Lost(server) if server == "other"));
    drop((client, rx, hubs));
    assert!(restart(&stand, false));
    assert_eq!(opened().1, ["here", "to you"]);
    // A session the server no longer takes ends them all.
    assert!(!restart(&stand, true));
    let (client, rx, _hubs) = signed_in(&stand, true);
    let (ticket, none) = opened();
    assert!(none.is_empty());
    // So does signing out.
    write(ticket);
    assert!(client.command(Command::Logout));
    served_until(&stand, OK, &client, &rx, |e| matches!(e, Event::Ended(_)));
    let (client, rx, mut hubs) = signed_in(&stand, true);
    let (ticket, none) = opened();
    assert!(none.is_empty());
    // And the server ending the session under the app.
    write(ticket);
    hubs[0]
        .close(Some(CloseFrame {
            code: CloseCode::from(4401),
            reason: "".into(),
        }))
        .unwrap();
    let _ = hubs[0].flush();
    served_until(&stand, OK, &client, &rx, |e| matches!(e, Event::Ended(_)));
    let _run = signed_in(&stand, true);
    assert!(opened().1.is_empty());
}
