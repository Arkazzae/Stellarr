//! What the client keeps while the server cannot say what the viewer sees:
//! after a lost connection, and after a change it could not look at.
use super::*;
use stellarr_cache::{Cache, HistoryPage, Scope};
use stellarr_client::{
    social::{Op as Private, View},
    voice::{Controller, Update},
};

const OTHER: &str = "other";

/// A signed-in client that is live in `general`, with the rows of `general`
/// and `other` kept on this device.
struct Live {
    server: Server,
    client: Client,
    rx: mpsc::Receiver<()>,
    ws: Option<WebSocket<TcpStream>>,
    dir: std::path::PathBuf,
    voice: Option<Controller>,
}
impl Drop for Live {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn quiet(cursor: &str) -> Value {
    json!({"changes":[],"nextCursor":cursor,"hasMore":false,"resetRequired":false})
}
/// The bootstrap of a server with a call room and these channels.
fn seen(rooms: &[&str]) -> Value {
    let mut channels = vec![json!({"kind":"voice","id":"v","name":"Call"})];
    channels.extend(
        rooms
            .iter()
            .map(|id| json!({"kind":"text","id":id,"name":id})),
    );
    json!({"user":{"id":"user","displayName":"Test"},
        "server":{"id":"srv","name":"Server"},"channels":channels})
}

impl Live {
    fn new() -> Self {
        let server = Server::new();
        let dir = std::env::temp_dir().join(new_message_id());
        let scope = |id: &str| Scope {
            origin: server.origin.clone(),
            server_id: "srv".into(),
            user_id: "user".into(),
            channel_id: id.into(),
        };
        let mut other = message("8");
        other["channelId"] = json!(OTHER);
        for (id, row) in [("general", message("1")), (OTHER, other)] {
            let mut cache = Cache::new(scope(id), 1000);
            assert!(cache.replace(HistoryPage {
                messages: vec![serde_json::from_value(row).unwrap()],
                next_cursor: None,
                sync_cursor: "1".into(),
            }));
            cache.save(&dir).unwrap();
        }
        let (client, rx) = server.client(Some(dir.clone()));
        server.reply(server.accept(), "POST /api/auth/login", json!({}));
        let mut live = Self {
            server,
            client,
            rx,
            ws: None,
            dir,
            voice: None,
        };
        live.answer(seen(&["general", OTHER]));
        let (sync, hub) = history_and_hub(&live.server);
        live.server.reply(sync, SYNC, quiet("1"));
        live.ws = Some(live.server.join(hub));
        live.read_again(quiet("1"));
        while live.voice.is_none() {
            if let Event::Bootstrap { voice, .. } = live.next() {
                live.voice = Some(*voice);
            }
        }
        live.wait_live();
        live
    }
    fn next(&self) -> Event {
        channel_event(&self.client, &self.rx, Instant::now() + LIMIT)
    }
    /// Waits until the client is live and returns the rows it showed last.
    /// The session neither ends nor starts over on the way.
    fn wait_live(&self) -> Vec<String> {
        let mut rows = vec![];
        loop {
            match self.next() {
                Event::Status("Live") => return rows,
                Event::Snapshot { messages, .. } => {
                    rows = messages.iter().map(|m| m.id.clone()).collect();
                }
                Event::Bootstrap { .. } => panic!("started over"),
                Event::Ended(reason) | Event::Error(reason) => panic!("{reason}"),
                _ => {}
            }
        }
    }
    fn say(&mut self, name: &str, data: Value) {
        let event = json!({"type":"event","name":name,"data":data});
        let ws = self.ws.as_mut().unwrap();
        ws.send(Message::text(event.to_string())).unwrap();
    }
    /// The hub goes away and comes back.
    fn reconnect(&mut self) {
        drop(self.ws.take());
        self.reconnecting();
        self.ws = Some(self.server.join(self.server.accept()));
    }
    /// The hub goes away for so long that the next attempt has its time in
    /// eight seconds.
    fn away(&mut self) {
        drop(self.ws.take());
        self.reconnecting();
        for _ in 0..3 {
            self.still_away();
        }
    }
    /// The next attempt finds no hub.
    fn still_away(&self) {
        drop(self.server.accept());
        self.reconnecting();
    }
    /// The next attempt comes at once, and the hub is there.
    fn called_back(&mut self) {
        let asked = Instant::now();
        let hub = self.server.accept();
        assert!(asked.elapsed() < Duration::from_secs(5));
        self.ws = Some(self.server.join(hub));
        self.answer(seen(&["general", OTHER]));
    }
    /// Calls the person of the conversation and returns the call's own
    /// connection to the hub.
    fn call(&mut self, encrypted: bool) -> WebSocket<TcpStream> {
        let voice = self.voice.as_mut().unwrap();
        voice.call("dm", "Them", "them", encrypted);
        // There may be no microphone here, and a muted call needs none.
        voice.mute();
        self.server.greet(self.server.accept())
    }
    /// The words the call ended with.
    fn call_failed(&self) -> &'static str {
        loop {
            if let Event::Voice(Update::Failed(_, why)) = self.next() {
                return why;
            }
        }
    }
    fn reconnecting(&self) {
        let event = self.next();
        assert!(
            matches!(event, Event::Status("Reconnecting")),
            "{event:?} instead"
        );
    }
    fn answer(&self, data: Value) {
        self.server
            .reply(self.server.accept(), "GET /api/bootstrap", data);
    }
    fn refuse(&self, status: &str) {
        let asked = self.server.accept();
        self.server
            .answer(asked, "GET /api/bootstrap", status, Some(json!({})));
    }
    /// The request arrives and its answer is lost.
    fn lose(&self) {
        let asked = self.server.accept();
        self.server.respond_nothing(asked, "GET /api/bootstrap");
    }
    /// The reads of the open channel once it is joined.
    fn read_again(&self, journal: Value) {
        self.server.reply(
            self.server.accept(),
            HISTORY,
            json!({"messages":[message("1")],"syncCursor":"1","nextCursor":null}),
        );
        self.server.reply(self.server.accept(), SYNC, journal);
    }
    fn kept(&self, id: &str) -> bool {
        let scope = Scope {
            origin: self.server.origin.clone(),
            server_id: "srv".into(),
            user_id: "user".into(),
            channel_id: id.into(),
        };
        Cache::load(&self.dir, scope, 1000).is_ok_and(|c| !c.is_empty())
    }
}
const HISTORY: &str = "GET /api/channels/general/messages";
const SYNC: &str = "GET /api/channels/general/messages/sync?after=1";

/// After a reconnect the server's answer fails once, as `fail` makes it, and
/// comes the next time. Session, history and what is on screen stay.
fn comes_back(fail: impl FnOnce(&Live), patience: Duration) {
    let mut live = Live::new();
    live.reconnect();
    fail(&live);
    let event = channel_event(&live.client, &live.rx, Instant::now() + patience);
    assert!(
        matches!(event, Event::Status("Reconnecting")),
        "{event:?} instead"
    );
    // The hub is back, but who may read what is not known yet: nothing it
    // says is taken.
    let mut unseen = message("2");
    unseen["author"]["id"] = json!("them");
    unseen["createdAt"] = json!("2025-01-01T10:00:01Z");
    live.say("MessageCreated", unseen.clone());
    live.say("PresenceChanged", json!({"userId":"them","presence":"dnd"}));
    assert!(live.kept("general") && live.kept(OTHER));
    live.answer(seen(&["general", OTHER]));
    assert!(matches!(live.next(), Event::ChannelLayout { .. }));
    let mut journal = quiet("2");
    journal["changes"] = json!([{"kind":"upsert","cursor":"2","messageId":"2","message":unseen}]);
    live.read_again(journal);
    assert_eq!(live.wait_live(), ["1", "2"]);
    assert!(live.client.command(Command::Older("general".into())));
}

#[test]
fn a_connection_lost_while_the_server_is_asked_ends_nothing() {
    comes_back(Live::lose, LIMIT);
}
#[test]
fn a_bad_gateway_ends_nothing() {
    comes_back(|live| live.refuse("502 Bad Gateway"), LIMIT);
}
#[test]
fn a_server_that_is_not_ready_ends_nothing() {
    comes_back(|live| live.refuse("503 Service Unavailable"), LIMIT);
}
/// Every instance answers this address, so a proxy did.
#[test]
fn a_proxy_that_knows_no_server_ends_nothing() {
    comes_back(|live| live.refuse("404 Not Found"), LIMIT);
}
/// The server takes the request and never answers it.
#[test]
fn a_server_that_does_not_answer_in_time_ends_nothing() {
    let held = std::cell::RefCell::new(None);
    comes_back(
        |live| *held.borrow_mut() = Some(live.server.accept()),
        Duration::from_secs(15) + LIMIT,
    );
}

#[test]
fn a_refused_connection_ends_nothing() {
    let mut live = Live::new();
    let address = live.server.socket.local_addr().unwrap();
    // Nobody listens at the server's address, while the hub is still there.
    live.server.socket = TcpListener::bind("127.0.0.1:0").unwrap();
    live.say("ChannelAccessChanged", json!({"serverId":"srv"}));
    assert!(matches!(live.next(), Event::Withheld(_)));
    live.reconnecting();
    assert!(live.kept("general") && live.kept(OTHER));
    live.server.socket = TcpListener::bind(address).unwrap();
    live.answer(seen(&["general", OTHER]));
    live.read_again(quiet("1"));
    assert_eq!(live.wait_live(), ["1"]);
}

#[test]
fn only_a_refusal_ends_the_session_and_takes_the_history() {
    use stellarr_client::Stop;
    // Without its session the app is over. Without access it stops on the
    // card that says so, and can be tried again there.
    for (status, over) in [("401 Unauthorized", true), ("403 Forbidden", false)] {
        let mut live = Live::new();
        live.reconnect();
        live.lose();
        live.reconnecting();
        assert!(live.kept("general") && live.kept(OTHER));
        live.refuse(status);
        let event = live.next();
        assert!(
            match event {
                Event::Ended("Sesja wygasła. Zaloguj się ponownie, aby kontynuować.") => over,
                Event::Stopped(Stop::Broken) => !over,
                _ => false,
            },
            "{status}: {event:?}"
        );
        assert!(!live.kept("general") && !live.kept(OTHER));
        let asks = live.client.command(Command::Older("general".into()));
        assert_eq!(asks, !over);
    }
}

#[test]
fn a_change_nobody_could_look_at_withholds_what_it_may_have_taken() {
    let mut live = Live::new();
    live.say("ChannelAccessChanged", json!({"serverId":"srv"}));
    // Hold the access check past the longest delay for a bot refresh.
    // The old room must not ask for commands before access is known.
    let checking = live.server.accept();
    std::thread::sleep(Duration::from_millis(5200));
    live.server.respond_nothing(checking, "GET /api/bootstrap");
    // Any room may be gone, so none is shown and none is lost.
    let Event::Withheld(layout) = live.next() else {
        panic!("still shown")
    };
    assert!(layout.rooms.is_empty());
    live.reconnecting();
    let rooms = ["v", "general", OTHER].map(|id| json!({"id":id,"sectionId":null}));
    live.say(
        "ChannelLayoutChanged",
        json!({"serverId":"srv","channels":rooms}),
    );
    live.refuse("502 Bad Gateway");
    live.reconnecting();
    assert!(live.kept("general") && live.kept(OTHER));
    // The server answers: one room was taken, and only that goes.
    live.answer(seen(&["general"]));
    let Event::ChannelLayout { layout, .. } = live.next() else {
        panic!("no rooms")
    };
    let ids: Vec<_> = layout.rooms.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, ["v", "general"]);
    live.read_again(quiet("1"));
    assert_eq!(live.wait_live(), ["1"]);
    assert!(live.kept("general") && !live.kept(OTHER));
}

#[test]
fn a_lost_connection_hides_what_a_change_may_have_taken_until_it_is_back() {
    let mut live = Live::new();
    // The new order leaves one room out, and then the server is gone.
    let rooms = ["v", "general"].map(|id| json!({"id":id,"sectionId":null}));
    live.say(
        "ChannelLayoutChanged",
        json!({"serverId":"srv","channels":rooms}),
    );
    live.lose();
    drop(live.ws.take());
    let Event::Withheld(layout) = live.next() else {
        panic!("still shown")
    };
    let ids: Vec<_> = layout.rooms.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, ["v", "general"]);
    live.reconnecting();
    live.reconnecting();
    // A room opened now is read, but no answer takes it from the viewer.
    assert!(live.client.command(Command::Select(OTHER.into())));
    assert!(matches!(live.next(), Event::Status("Syncing")));
    let asked = live.server.accept();
    let read = "GET /api/channels/other/messages/sync?after=1";
    live.server
        .answer(asked, read, "404 Not Found", Some(json!({})));
    assert!(matches!(
        live.next(),
        Event::Error(stellarr_client::NETWORK)
    ));
    assert!(live.kept(OTHER));
}

/// The lists with one conversation, protected as `state` says.
fn social(state: &str) -> Value {
    let peer = json!({"id":"them","username":"them","displayName":"Them"});
    json!({"friends":[],"requests":[],"blocked":[],"conversations":[
        {"id":"dm","peer":peer,"unread":0,"encryption":{"state":state}}]})
}

const LISTS: &str = "GET /api/social";
fn answer(live: &Live, path: &str, data: Value) {
    let asked = live.server.accept_foreground(path);
    live.server.reply(asked, path, data);
}
fn heard(live: &Live) -> View {
    loop {
        match live.next() {
            Event::Social(view) => return view,
            Event::Ended(reason) | Event::Error(reason) => panic!("{reason}"),
            _ => {}
        }
    }
}
/// Opens the conversation, a plain one.
fn open_plain(live: &Live) {
    let read = Command::Social(Private::Read("dm".into(), None));
    assert!(live.client.command(read));
    let page = json!({"messages":[],"nextCursor":null});
    answer(live, "GET /api/social/conversations/dm/messages", page);
    answer(live, LISTS, social("off"));
    let view = heard(live);
    assert!(matches!(&view, View::Conversation(list, ..) if list.conversations[0].plain()));
}
/// Sends a message there and returns the id it goes under.
fn send(live: &Live) -> String {
    let key = new_message_id();
    let op = Private::Send {
        conversation: "dm".into(),
        peer: "them".into(),
        text: "tajne".into(),
        key: key.clone(),
    };
    assert!(live.client.command(Command::Social(op)));
    key
}

/// What the other person changed meanwhile is known before a word goes out.
#[test]
fn private_messages_wait_until_the_conversation_was_asked_for_again() {
    let mut live = Live::new();
    open_plain(&live);

    live.reconnect();
    live.answer(seen(&["general", OTHER]));
    assert!(matches!(live.next(), Event::ChannelLayout { .. }));
    // Who may be written to how is lost: everything is asked for again.
    let asked = live.server.accept_foreground(LISTS);
    live.server.respond_nothing(asked, LISTS);
    live.reconnecting();
    send(&live);
    live.answer(seen(&["general", OTHER]));
    answer(&live, LISTS, social("on"));
    let view = heard(&live);
    assert!(matches!(&view, View::Back(list) if !list.conversations[0].plain()));
    live.read_again(quiet("1"));
    live.wait_live();
    // They switched encryption on: plaintext no longer goes there, neither
    // what waited nor what comes after it.
    let refused = |view| matches!(view, View::Error(stellarr_client::INVALID));
    assert!(refused(heard(&live)));
    send(&live);
    assert!(refused(heard(&live)));
}

/// Nobody who writes waits for the time of the next attempt, and what was
/// written is refused only while there is no server.
#[test]
fn a_private_message_calls_the_connection_back_and_goes_out_with_it() {
    let mut live = Live::new();
    open_plain(&live);
    live.away();
    send(&live);
    live.still_away();
    assert!(matches!(
        heard(&live),
        View::Error("Poczekaj na ponowne połączenie.")
    ));
    let key = send(&live);
    live.called_back();
    answer(&live, LISTS, social("off"));
    assert!(matches!(heard(&live), View::Back(_)));
    live.read_again(quiet("1"));
    answer(&live, LISTS, social("off"));
    let path = "POST /api/social/conversations/dm/messages";
    let author = json!({"id":"user","username":"user","displayName":"Test"});
    let sent = json!({"id":key,"channelId":"dm","author":author,"content":"tajne",
        "createdAt":"2025-01-01T10:00:01Z","encrypted":null,"system":null,"attachments":[]});
    let post = live.server.accept_foreground(path);
    assert_eq!(live.server.reply(post, path, sent)["clientMessageId"], key);
    assert!(matches!(heard(&live), View::Sent(message) if message.id == key));
}

/// The next frame of the call's own connection, if it says anything more.
fn said(call: &mut WebSocket<TcpStream>) -> Option<Value> {
    match call.read() {
        Ok(Message::Text(text)) => Some(serde_json::from_str(&text).unwrap()),
        _ => None,
    }
}

/// A private call waits for the connection as a message does.
#[test]
fn a_private_call_starts_once_the_connection_is_back() {
    let mut live = Live::new();
    open_plain(&live);
    live.away();
    let mut call = live.call(false);
    live.called_back();
    answer(&live, LISTS, social("off"));
    // Whether the conversation is still plain is asked right before it.
    answer(&live, LISTS, social("off"));
    let joins = said(&mut call).unwrap();
    assert_eq!(
        (&joins["method"], &joins["args"]),
        (&json!("JoinVoice"), &json!(["dm"]))
    );
}

/// Nor does one start without a server, or before the keys were read again.
#[test]
fn a_private_call_fails_while_there_is_no_server() {
    let mut live = Live::new();
    open_plain(&live);
    live.away();
    let mut call = live.call(false);
    live.still_away();
    assert_eq!(live.call_failed(), stellarr_client::NETWORK);
    assert_eq!(said(&mut call), None);
    // Encryption was switched on meanwhile, and nothing is unlocked here.
    let mut call = live.call(true);
    live.called_back();
    answer(&live, LISTS, social("on"));
    assert_ne!(live.call_failed(), stellarr_client::NETWORK);
    assert_eq!(said(&mut call), None);
}

/// Whoever hangs up meanwhile, this side or the one that called: no seat is
/// taken any more, which would call the other one.
#[test]
fn a_private_call_that_ends_while_it_waits_never_starts() {
    let mut live = Live::new();
    open_plain(&live);
    live.away();
    let mut call = live.call(false);
    // The attempt it asked for, which gets no answer yet.
    let _hub = live.server.accept();
    live.voice.as_mut().unwrap().select(None);
    assert_eq!(said(&mut call), None);

    let mut call = live.call(false);
    let them = json!({"userId":"them","displayName":"Them","muted":false});
    for (sequence, seated) in [(1, vec![them]), (2, vec![])] {
        let event = json!({"type":"event","name":"VoiceParticipantChanged","data":
            {"channelId":"dm","sequence":sequence,"participants":seated}});
        call.send(Message::text(event.to_string())).unwrap();
    }
    live.call_failed();
    assert_eq!(said(&mut call), None);
}

/// A file on its way into the downloads folder needs no hub.
#[test]
fn a_file_being_saved_goes_on_while_away_and_ends_with_the_session() {
    use std::io::ErrorKind::{ConnectionAborted, ConnectionReset};
    use stellarr_client::chat_ops::{Op, saves::Step};
    let mut live = Live::new();
    let mut row = message("2");
    row["createdAt"] = json!("2025-01-01T10:00:01Z");
    row["attachments"] = json!([{"id":"asset","name":"a.bin","size":10,
        "contentType":"application/octet-stream"}]);
    live.say("MessageCreated", row);
    while !matches!(live.next(), Event::Snapshot { messages, .. } if messages.len() == 2) {}
    let save = Op::Download("2".into(), "asset".into());
    assert!(live.client.command(Command::Chat("general".into(), save)));
    let mut asked = BufReader::new(live.server.accept());
    let mut head = String::new();
    while asked.read_line(&mut head).unwrap() > 0 && !head.ends_with("\r\n\r\n") {}
    assert!(head.starts_with("GET /assets/asset HTTP/1.1\r\n"));

    drop(live.ws.take());
    while !matches!(live.next(), Event::Status("Reconnecting")) {}
    live.ws = Some(live.server.join(live.server.accept()));
    live.refuse("502 Bad Gateway");
    live.reconnecting();
    let part = b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\npart";
    asked.get_mut().write_all(part).unwrap();
    let event = live.next();
    assert!(
        matches!(&event, Event::Saving(id, Step::Got { got: 4, size: 10 }) if id == "asset"),
        "{event:?}"
    );
    live.refuse("401 Unauthorized");
    assert!(matches!(live.next(), Event::Ended(_)));
    // Nobody reads the rest.
    if let Err(e) = asked.read_to_end(&mut Vec::new()) {
        assert!(matches!(e.kind(), ConnectionReset | ConnectionAborted));
    }
}

/// The same for one of a private message, which holds up nothing that is
/// sent there meanwhile.
#[test]
fn a_private_file_being_saved_keeps_no_message_or_file_back() {
    use stellarr_client::chat_ops::uploads::Source;
    let live = Live::new();
    open_plain(&live);
    let file = json!({"id":"asset","name":"a.bin","size":10,
        "contentType":"application/octet-stream"});
    let file = Box::new(serde_json::from_value(file).unwrap());
    let save = Command::Social(Private::SaveFile(file));
    assert!(live.client.command(save));
    let saved = live.server.accept_foreground("GET /assets/asset");

    let key = send(&live);
    answer(&live, LISTS, social("off"));
    let author = json!({"id":"user","username":"user","displayName":"Test"});
    let sent = json!({"id":key,"channelId":"dm","author":author,"content":"tajne",
        "createdAt":"2025-01-01T10:00:01Z","encrypted":null,"system":null,"attachments":[]});
    answer(&live, "POST /api/social/conversations/dm/messages", sent);
    assert!(matches!(heard(&live), View::Sent(message) if message.id == key));
    let source = Source::Bytes {
        name: "b.txt".into(),
        data: std::sync::Arc::from(*b"b"),
    };
    let op = Private::SendFile {
        conversation: "dm".into(),
        peer: "them".into(),
        text: String::new(),
        key: new_message_id(),
        files: vec![source.into()],
    };
    assert!(live.client.command(Command::Social(op)));
    answer(&live, LISTS, social("off"));
    live.server.accept_foreground("POST /api/uploads/images");
    drop(saved);
}

impl Live {
    /// The rail as the client was told of it next, by the channels' ids.
    fn told_rooms(&self) -> Vec<String> {
        loop {
            match self.next() {
                Event::ChannelLayout { layout, .. } => {
                    return layout.rooms.iter().map(|r| r.id.clone()).collect();
                }
                Event::Status(_) | Event::Snapshot { .. } => {}
                other => panic!("{other:?} instead"),
            }
        }
    }
}

/// Servers up to 0.7.0 say nothing of a channel that was made. The first word
/// about it does.
#[test]
fn an_event_about_a_channel_nobody_told_of_brings_the_channel() {
    let mut live = Live::new();
    let written = |id: &str, room: &str, at: &str| {
        let mut post = message(id);
        post["channelId"] = json!(room);
        post["author"]["id"] = json!("them");
        post["createdAt"] = json!(at);
        post
    };
    live.say(
        "MessageCreated",
        written("9", "news", "2025-01-01T10:00:01Z"),
    );
    // The server marks the channel at this first look, after the message.
    let mut data = seen(&["general", OTHER, "news"]);
    data["channelReads"] = json!({"news":"2025-01-01T10:00:02Z"});
    live.answer(data);
    assert_eq!(live.told_rooms(), ["v", "general", OTHER, "news"]);
    let unread = |live: &Live| loop {
        match live.next() {
            Event::Unread(id, n) if n > 0 => return (id, n),
            Event::Unread(..) | Event::Post(_) => {}
            other => panic!("{other:?} instead"),
        }
    };
    assert_eq!(unread(&live), ("news".into(), 1));

    // One that is not the viewer's is asked about once.
    for id in ["10", "11"] {
        live.say(
            "MessageCreated",
            written(id, "elsewhere", "2025-01-01T10:00:03Z"),
        );
        if id == "10" {
            live.answer(seen(&["general", OTHER, "news"]));
            live.told_rooms();
        }
    }
    live.say(
        "MessageCreated",
        written("12", "news", "2025-01-01T10:00:04Z"),
    );
    assert_eq!(unread(&live), ("news".into(), 2));
}

#[test]
fn a_burst_of_changes_is_read_at_most_twice() {
    let mut live = Live::new();
    let change = json!({"serverId":"srv"});
    live.say("ChannelAccessChanged", change.clone());
    let asked = live.server.accept();
    for _ in 0..5 {
        live.say("ChannelAccessChanged", change.clone());
    }
    live.say("PresenceChanged", json!({"userId":"them","presence":"dnd"}));
    std::thread::sleep(Duration::from_millis(200));
    // What came since that question is read once more, and only once.
    live.server.reply(
        asked,
        "GET /api/bootstrap",
        seen(&["general", OTHER, "one"]),
    );
    assert_eq!(live.told_rooms().len(), 4);
    live.answer(seen(&["general", OTHER, "one", "two"]));
    assert_eq!(live.told_rooms().len(), 5);
    loop {
        match live.next() {
            Event::Presence(id, _) => break assert_eq!(id, "them"),
            Event::ChannelLayout { .. } => panic!("read again"),
            _ => {}
        }
    }
}

#[test]
fn a_window_back_in_front_asks_what_was_never_told() {
    let live = Live::new();
    // Right after an answer there is nothing to ask.
    assert!(live.client.command(Command::Badge));
    std::thread::sleep(Duration::from_millis(5100));
    assert!(live.client.command(Command::Badge));
    live.answer(seen(&["general", OTHER, "made"]));
    assert_eq!(live.told_rooms(), ["v", "general", OTHER, "made"]);
}

#[test]
fn the_list_of_servers_takes_what_each_connection_hears() {
    let mut live = Live::new();
    let listed = |live: &Live| loop {
        match live.next() {
            Event::Servers(list) => return list.into_iter().map(|s| s.name).collect::<Vec<_>>(),
            Event::Status(_) | Event::Snapshot { .. } => {}
            other => panic!("{other:?} instead"),
        }
    };
    let crew =
        |name: &str| json!({"serverId":"crew","server":{"id":"crew","name":name,"iconUrl":null}});
    live.say("ServerListChanged", crew("Crew"));
    assert_eq!(listed(&live), ["Server", "Crew"]);
    // The same again is no news.
    live.say("ServerListChanged", crew("Crew"));
    live.say("ServerListChanged", crew("Crew of nine"));
    assert_eq!(listed(&live), ["Server", "Crew of nine"]);
    live.say(
        "ServerListChanged",
        json!({"serverId":"crew","server":null}),
    );
    assert_eq!(listed(&live), ["Server"]);
    // Being removed is told by every version of the server.
    live.say("ServerListChanged", crew("Crew"));
    assert_eq!(listed(&live), ["Server", "Crew"]);
    live.say(
        "ServerAccessRevoked",
        json!({"serverId":"crew","kind":"kicked"}),
    );
    assert_eq!(listed(&live), ["Server"]);
    // A server that went while it was chosen refuses the switch.
    assert!(live.client.command(Command::Server("crew".into())));
    while !matches!(live.next(), Event::SwitchFailed) {}
}
