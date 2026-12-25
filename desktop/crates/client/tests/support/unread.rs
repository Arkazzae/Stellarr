//! What the rail counts of channels nobody opened, against the real API: from
//! the first screen, while connected, and after a lost connection.
use super::*;
use std::collections::BTreeMap;
use stellarr_client::{live, social::View as Direct};
use tokio::{io::copy_bidirectional, net::TcpListener, sync::watch, task::JoinHandle};

/// A way to the server that can be cut, so that things happen while the
/// client is away.
pub(super) struct Line {
    pub origin: String,
    pub up: watch::Sender<bool>,
    task: JoinHandle<()>,
}
impl Drop for Line {
    fn drop(&mut self) {
        self.task.abort();
    }
}
impl Line {
    pub async fn to(server: &Server) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let target = server.origin.strip_prefix("http://").unwrap().to_owned();
        let (up, seen) = watch::channel(true);
        let task = tokio::spawn(async move {
            loop {
                let mut from = listener.accept().await.unwrap().0;
                let (target, mut seen) = (target.clone(), seen.clone());
                tokio::spawn(async move {
                    if !*seen.borrow_and_update() {
                        return;
                    }
                    let mut to = tokio::net::TcpStream::connect(target).await.unwrap();
                    tokio::select! {
                        _ = copy_bidirectional(&mut from, &mut to) => {}
                        _ = seen.changed() => {}
                    }
                });
            }
        });
        Self { origin, up, task }
    }
}

/// Another signed-in session, over plain HTTP.
pub(super) struct Person {
    pub http: Http,
    pub cookie: header::HeaderValue,
    pub origin: String,
    pub id: String,
}
impl Person {
    pub async fn register(server: &Server, name: &str, password: &str, key: (&str, &str)) -> Self {
        let origin = server.origin.clone();
        let body = json!({"username":name.to_lowercase(),"displayName":name,"email":format!("{}@example.test",name.to_lowercase()),"password":password,key.0:key.1});
        let response = http(&origin, None)
            .post(format!("{origin}/api/auth/register"))
            .json(&body)
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
        let mut cookie: header::HeaderValue = response
            .headers()
            .get_all(header::SET_COOKIE)
            .iter()
            .filter_map(|line| line.to_str().ok()?.split(';').next())
            .find(|pair| pair.starts_with("stellarr-dev-session="))
            .unwrap()
            .parse()
            .unwrap();
        cookie.set_sensitive(true);
        let person = Self {
            http: http(&origin, Some(cookie.clone())),
            cookie,
            origin,
            id: String::new(),
        };
        let me = person.call("GET", "/api/me", "", json!(null)).await;
        Self {
            id: me["id"].as_str().unwrap().into(),
            ..person
        }
    }
    /// One request, on a server where one is named.
    pub async fn call(&self, method: &str, path: &str, server: &str, body: Value) -> Value {
        let url = format!("{}{path}", self.origin);
        let mut request = self.http.request(method.parse().unwrap(), url);
        if !server.is_empty() {
            request = request.header("x-stellarr-server", server);
        }
        if !body.is_null() {
            request = request.json(&body);
        }
        let response = request.send().await.unwrap().error_for_status().unwrap();
        let text = response.text().await.unwrap();
        serde_json::from_str(&text).unwrap_or(Value::Null)
    }
    pub async fn channel(&self, server: &str, name: &str) -> String {
        let body = json!({"name":name,"kind":"text"});
        let made = self.call("POST", "/api/admin/channels", server, body).await;
        made["id"].as_str().unwrap().into()
    }
    pub async fn post(&self, server: &str, channel: &str, text: &str) -> Value {
        let body = json!({"content":text,"clientMessageId":new_message_id()});
        let path = format!("/api/channels/{channel}/messages");
        self.call("POST", &path, server, body).await
    }
    async fn posts(&self, server: &str, channel: &str, count: usize) {
        for i in 0..count {
            self.post(server, channel, &format!("message {i}")).await;
        }
    }
    async fn read(&self, server: &str, channel: &str) -> String {
        let path = format!("/api/channels/{channel}/read");
        let receipt = self.call("PUT", &path, server, json!(null)).await;
        receipt["lastReadAt"].as_str().unwrap().into()
    }
    async fn marks(&self, server: &str) -> Value {
        let path = "/api/bootstrap";
        self.call("GET", path, server, json!(null)).await["channelReads"].take()
    }
}

/// The host, who made everything, and the owner of the client under test.
pub(super) struct World {
    pub server: Server,
    pub password: String,
    pub host: Person,
    pub reader: Person,
    pub home: String,
    pub first: String,
}
pub(super) async fn world() -> World {
    let (server, code) = server();
    let password = format!("Qa7!{}", new_message_id());
    let host = Person::register(&server, "Host", &password, ("setupCode", &code)).await;
    let invite = host.call("POST", "/api/admin/invites", "", json!({})).await;
    let code = invite["url"].as_str().unwrap().rsplit('/').next().unwrap();
    let reader = Person::register(&server, "Owner", &password, ("inviteCode", code)).await;
    let data = host.call("GET", "/api/bootstrap", "", json!(null)).await;
    let first = data["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["kind"] == "text")
        .unwrap();
    World {
        home: data["server"]["id"].as_str().unwrap().into(),
        first: first["id"].as_str().unwrap().into(),
        server,
        password,
        host,
        reader,
    }
}

/// The client, and what its rail has been told.
struct Rail {
    client: Client,
    wake: Arc<Notify>,
    /// Channels with unread messages, the open one left out as the app does.
    counts: BTreeMap<String, u32>,
    open: String,
    /// The lists of threads it was handed, in order, by their channel.
    threads: Vec<(String, Vec<String>)>,
    direct: u64,
    inbox: Option<u64>,
    live: bool,
    lost: bool,
}
impl Rail {
    fn start(origin: &str, password: &str) -> Self {
        let wake = Arc::new(Notify::new());
        let signal = wake.clone();
        let credentials = Credentials {
            origin: origin.into(),
            username: "owner".into(),
            password: password.into(),
            server_id: None,
            cache_dir: None,
        };
        Self {
            client: Client::start(credentials, move || signal.notify_one()).unwrap(),
            wake,
            counts: BTreeMap::new(),
            open: String::new(),
            threads: vec![],
            direct: 0,
            inbox: None,
            live: false,
            lost: false,
        }
    }
    fn take(&mut self) {
        while let Some(event) = self.client.try_recv() {
            match event {
                Event::Bootstrap { channels, .. } => {
                    self.counts.clear();
                    self.live = false;
                    self.open = channels[0].id.clone();
                }
                Event::Unread(id, 0) => {
                    self.counts.remove(&id);
                }
                Event::Unread(id, n) => {
                    self.counts.insert(id, n);
                }
                Event::Threads(id, list) => {
                    self.threads
                        .push((id, list.into_iter().map(|t| t.root.id).collect()));
                }
                Event::Social(Direct::Sync(list)) => {
                    self.direct = list.conversations.iter().map(|c| c.unread).sum();
                }
                Event::Refreshed(answer) => {
                    use stellarr_client::chat_ops::agenda::View;
                    if let Ok(live::Page::Agenda(View::Inbox(page))) = &answer.1 {
                        self.inbox = Some(page.unread_count);
                    }
                }
                Event::Status("Live") => self.live = true,
                Event::Status("Reconnecting") => (self.live, self.lost) = (false, true),
                Event::Error(e) => panic!("client error: {e}"),
                Event::Ended(e) => panic!("client ended: {e}"),
                _ => {}
            }
        }
    }
    async fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        let limit = Duration::from_secs(20);
        let end = Instant::now() + limit;
        loop {
            self.take();
            if done(self) {
                return;
            }
            let left = end.saturating_duration_since(Instant::now());
            assert!(!left.is_zero(), "{what}: {:?}", self.shown());
            let _ = tokio::time::timeout(left, self.wake.notified()).await;
        }
    }
    fn shown(&self) -> BTreeMap<String, u32> {
        let mut counts = self.counts.clone();
        counts.remove(&self.open);
        counts
    }
    /// The rail shows exactly these counts, and goes on showing them.
    async fn shows(&mut self, what: &str, counts: &[(&String, u32)]) {
        let counts: BTreeMap<_, _> = counts.iter().map(|(id, n)| ((*id).clone(), *n)).collect();
        self.until(what, |rail| rail.live && rail.shown() == counts)
            .await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        self.take();
        assert_eq!(self.shown(), counts, "{what}");
    }
    /// As the app does it: the channel left is marked read.
    fn select(&mut self, channel: &str) {
        for command in [
            Command::Read(self.open.clone()),
            Command::Select(channel.into()),
        ] {
            assert!(self.client.command(command));
        }
        self.counts.remove(&self.open);
        self.open = channel.into();
        self.live = false;
    }
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "uses a disposable loopback API"]
async fn unread_counts_stand_from_the_first_screen() {
    let world = world().await;
    let (host, reader, home) = (&world.host, &world.reader, &world.home);
    let mut channels = vec![];
    for name in ["busy", "dozen", "muted", "mixed", "mine", "quiet", "thread"] {
        channels.push(host.channel(home, name).await);
    }
    let [busy, dozen, muted, mixed, mine, quiet, thread] = &channels[..] else {
        unreachable!()
    };
    let crew = host
        .call("POST", "/api/servers", "", json!({"name":"Crew"}))
        .await;
    let crew = crew["id"].as_str().unwrap();
    let elsewhere = host.channel(crew, "elsewhere").await;
    let invite = host
        .call("POST", "/api/admin/invites", crew, json!({}))
        .await;
    let code = invite["url"].as_str().unwrap().rsplit('/').next().unwrap();
    let join = format!("/api/invites/{code}/join");
    reader.call("POST", &join, "", json!(null)).await;
    let mute = json!({"mutedChannelIds":[muted]});
    reader.call("PATCH", "/api/me/preferences", "", mute).await;
    host.post(home, quiet, "read before").await;
    let root = host.post(home, thread, "root").await;
    // The reader has been on both servers, and everything until now is read.
    for server in [home.as_str(), crew] {
        for (channel, _) in reader.marks(server).await.as_object().unwrap() {
            reader.read(server, channel).await;
        }
    }

    host.posts(home, busy, 60).await;
    host.posts(home, dozen, 12).await;
    host.posts(home, muted, 3).await;
    host.posts(home, mixed, 2).await;
    reader.post(home, mixed, "own").await;
    host.post(home, mixed, "@owner, look").await;
    reader.posts(home, mine, 2).await;
    let reply =
        json!({"content":"reply","replyToMessageId":root["id"],"clientMessageId":new_message_id()});
    let path = format!("/api/channels/{thread}/messages");
    host.call("POST", &path, home, reply).await;
    host.posts(crew, &elsewhere, 4).await;
    let peer = json!({"userId":reader.id});
    let conversation = host
        .call("POST", "/api/social/conversations", "", peer)
        .await;
    let path = format!(
        "/api/social/conversations/{}/messages",
        conversation["id"].as_str().unwrap()
    );
    for text in ["hi", "there"] {
        let body = json!({"content":text,"clientMessageId":new_message_id()});
        host.call("POST", &path, "", body).await;
    }

    // The newest fifty count, as on the web. A mute hides no count, and a reply
    // counts on its channel. One's own messages count nowhere, and the server
    // takes what stood before them as read.
    let at_home = [(busy, 50), (dozen, 12), (muted, 3), (mixed, 1), (thread, 1)];
    let mut rail = Rail::start(&world.server.origin, &world.password);
    rail.shows("the first screen", &at_home).await;
    rail.until("private messages", |rail| rail.direct == 2)
        .await;
    let inbox = live::Read {
        user: reader.id.clone(),
        server: home.clone(),
        channel: rail.open.clone(),
        nonce: "bell".into(),
        target: live::Target::Inbox(None),
    };
    assert!(rail.client.command(Command::Refresh(vec![inbox])));
    rail.until("the mention", |rail| rail.inbox == Some(1))
        .await;

    // The other server shows its own channels, and home is as it was.
    assert!(rail.client.command(Command::Server(crew.into())));
    rail.until("the other server", |rail| rail.open != world.first)
        .await;
    rail.shows("the other server", &[(&elsewhere, 4)]).await;
    assert!(rail.client.command(Command::Server(home.clone())));
    rail.until("home again", |rail| rail.open == world.first)
        .await;
    rail.shows("home again", &at_home).await;

    // Marking one read in the rail clears it at once, here and on the server.
    let before = reader.marks(home).await[busy].clone();
    assert!(rail.client.command(Command::MarkRead(busy.clone())));
    rail.shows("marked read", &at_home[1..]).await;
    let after = reader.marks(home).await[busy].clone();
    assert!(after.as_str() > before.as_str(), "{before} {after}");
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "uses a disposable loopback API"]
async fn unread_counts_follow_other_sessions_and_a_lost_connection() {
    let world = world().await;
    let (host, reader, home) = (&world.host, &world.reader, &world.home);
    let mut channels = vec![];
    for name in ["a", "b", "c", "d", "e"] {
        channels.push(host.channel(home, name).await);
    }
    let [a, b, c, d, e] = &channels[..] else {
        unreachable!()
    };
    reader.marks(home).await;
    host.posts(home, a, 2).await;
    let doomed = host.post(home, b, "doomed").await;
    host.post(home, b, "stays").await;
    host.posts(home, c, 3).await;
    let line = Line::to(&world.server).await;
    let mut rail = Rail::start(&line.origin, &world.password);
    rail.shows("the first screen", &[(a, 2), (b, 2), (c, 3)])
        .await;

    // Read in another session, then a message, which goes again.
    reader.read(home, a).await;
    rail.shows("read elsewhere", &[(b, 2), (c, 3)]).await;
    let short = host.post(home, a, "short").await;
    rail.shows("a live message", &[(a, 1), (b, 2), (c, 3)])
        .await;
    let path = format!("/api/messages/{}", short["id"].as_str().unwrap());
    host.call("DELETE", &path, home, json!(null)).await;
    rail.shows("a deleted one", &[(b, 2), (c, 3)]).await;

    // A channel shows no count while it is open and none once it was left,
    // whatever came to it meanwhile.
    rail.select(c);
    rail.shows("opened", &[(b, 2)]).await;
    host.post(home, c, "seen").await;
    rail.until("seen", |rail| rail.counts.get(c) == Some(&4))
        .await;
    rail.select(&world.first);
    rail.shows("left", &[(b, 2)]).await;
    host.post(home, c, "after").await;
    rail.shows("after leaving", &[(b, 2), (c, 1)]).await;

    // Away: more than a page comes to one channel, one is read in another
    // session before its last message, and what was counted is deleted.
    line.up.send_replace(false);
    rail.until("the lost connection", |rail| rail.lost).await;
    host.posts(home, d, 60).await;
    host.posts(home, a, 2).await;
    reader.read(home, a).await;
    host.post(home, a, "last").await;
    let path = format!("/api/messages/{}", doomed["id"].as_str().unwrap());
    host.call("DELETE", &path, home, json!(null)).await;
    line.up.send_replace(true);
    rail.shows("after the gap", &[(a, 1), (b, 1), (c, 1), (d, 60)])
        .await;

    // Read in another session while messages come: what counts is what the
    // server stored after the mark, whatever order it all arrives in.
    let mut times = vec![];
    for i in 0..10 {
        times.push(host.post(home, e, "during").await["createdAt"].clone());
        if i == 5 {
            let (at, during) = tokio::join!(reader.read(home, e), host.post(home, e, "during"));
            times.push(during["createdAt"].clone());
            times.insert(0, json!(at));
        }
    }
    let moment = |at: &Value| at.as_str().unwrap().parse::<jiff::Timestamp>().unwrap();
    let mark = moment(&times[0]);
    let left = times[1..].iter().filter(|at| moment(at) > mark).count() as u32;
    let counts = [(a, 1), (b, 1), (c, 1), (d, 60), (e, left)];
    rail.shows("read while messages come", &counts).await;
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "uses a disposable loopback API"]
async fn threads_are_listed_at_the_start_and_again_where_a_gap_hid_a_change() {
    let world = world().await;
    let (host, home, first) = (&world.host, &world.home, &world.first);
    let mut channels = vec![];
    for name in ["a", "b", "c"] {
        channels.push(host.channel(home, name).await);
    }
    let [a, b, c] = &channels[..] else {
        unreachable!()
    };
    let start = async |channel: &str| {
        let root = host.post(home, channel, "root").await["id"].take();
        let reply =
            json!({"content":"reply","replyToMessageId":root,"clientMessageId":new_message_id()});
        let path = format!("/api/channels/{channel}/messages");
        host.call("POST", &path, home, reply).await;
        root.as_str().unwrap().to_owned()
    };
    world.reader.marks(home).await;
    let (in_a, in_b) = (start(a).await, start(b).await);
    host.post(home, c, "alone").await;
    let line = Line::to(&world.server).await;
    let mut rail = Rail::start(&line.origin, &world.password);
    let listed = |rail: &Rail, channel: &str| {
        let of = rail.threads.iter().filter(|(id, _)| id == channel);
        of.map(|(_, list)| list.clone()).collect::<Vec<_>>()
    };

    // Every channel is listed once, whether or not anyone opens it.
    rail.until("the threads", |rail| rail.threads.len() >= 4)
        .await;
    rail.shows("the counts", &[(a, 2), (b, 2), (c, 1)]).await;
    assert_eq!(listed(&rail, first), [Vec::<String>::new()]);
    assert_eq!(listed(&rail, a), [[in_a]]);
    assert_eq!(listed(&rail, b), [[in_b.clone()]]);
    assert_eq!(listed(&rail, c), [Vec::<String>::new()]);

    // A second thread is made while the client is away. Of the channels that
    // are not open, only that one is read again.
    rail.threads.clear();
    line.up.send_replace(false);
    rail.until("the lost connection", |rail| rail.lost).await;
    let second = start(b).await;
    line.up.send_replace(true);
    rail.shows("after the gap", &[(a, 2), (b, 4), (c, 1)]).await;
    rail.until("the new thread", |rail| rail.threads.len() >= 2)
        .await;
    let mut again = listed(&rail, b);
    assert_eq!(again.len(), 1);
    again[0].sort();
    let mut both = [in_b, second];
    both.sort();
    assert_eq!(again[0], both);
    assert_eq!(listed(&rail, first).len(), 1);
    assert_eq!(rail.threads.len(), 2, "{:?}", rail.threads);
}
