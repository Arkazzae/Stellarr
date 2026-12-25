//! What others do to the channels and servers of somebody who only watches,
//! against the real API: each change shows without any action of the
//! watcher's own, and what happened behind a cut line shows once it is back.
use super::{
    unread::{Line, Person, World, world},
    *,
};
use futures_util::{SinkExt, StreamExt};
use std::collections::BTreeMap;
use stellarr_client::{ServerInfo, chat_ops::admin::order::Layout, voice::Controller};
use tokio_tungstenite::tungstenite::{Message as Frame, client::IntoClientRequest};

/// How long a change may take to show.
const SOON: Duration = Duration::from_secs(2);

/// A desktop client that is looked at and not touched. It keeps what the app
/// hands to its rail.
struct Watcher {
    client: Client,
    wake: Arc<Notify>,
    server: String,
    servers: Vec<ServerInfo>,
    layout: Arc<Layout>,
    voice: Option<Controller>,
    members: Vec<String>,
    counts: BTreeMap<String, u32>,
    live: bool,
    lost: bool,
}
impl Watcher {
    async fn start(origin: &str, password: &str) -> Self {
        let wake = Arc::new(Notify::new());
        let signal = wake.clone();
        let credentials = Credentials {
            origin: origin.into(),
            username: "owner".into(),
            password: password.into(),
            server_id: None,
            cache_dir: None,
        };
        let mut watcher = Self {
            client: Client::start(credentials, move || signal.notify_one()).unwrap(),
            wake,
            server: String::new(),
            servers: vec![],
            layout: Arc::new(Layout {
                rooms: vec![],
                sections: vec![],
            }),
            voice: None,
            members: vec![],
            counts: BTreeMap::new(),
            live: false,
            lost: false,
        };
        watcher.live().await;
        watcher
    }
    fn take(&mut self) {
        while let Some(event) = self.client.try_recv() {
            match event {
                Event::Bootstrap {
                    layout,
                    voice,
                    server,
                    servers,
                    members,
                    ..
                } => {
                    self.server = server.id;
                    self.servers = servers;
                    self.layout = layout;
                    self.voice = Some(*voice);
                    self.members = members.into_iter().map(|m| m.display_name).collect();
                    self.counts.clear();
                    self.live = false;
                }
                Event::ChannelLayout { layout, context } => {
                    let voice = self.voice.as_mut().unwrap();
                    if let Some(context) = context {
                        voice.seat_lists(context.voice);
                        self.members = context
                            .members
                            .into_iter()
                            .map(|m| m.display_name)
                            .collect();
                    }
                    let rooms = layout.rooms.iter().filter(|r| r.kind == "voice");
                    voice.rooms = rooms
                        .map(|r| stellarr_client::Channel {
                            id: r.id.clone(),
                            name: r.name.clone(),
                        })
                        .collect();
                    self.layout = layout;
                }
                Event::Withheld(_) => panic!("rooms were withheld with the server there"),
                Event::Voice(update) => _ = self.voice.as_mut().unwrap().update(update),
                Event::Servers(servers) => self.servers = servers,
                Event::ServerUpdated(server) => {
                    let listed = self.servers.iter_mut().find(|s| s.id == server.id);
                    *listed.unwrap() = server;
                }
                Event::Unread(id, n) => _ = self.counts.insert(id, n),
                Event::Status("Live") => self.live = true,
                Event::Status("Reconnecting") => (self.live, self.lost) = (false, true),
                Event::Error(e) => panic!("client error: {e}"),
                Event::Ended(e) => panic!("client ended: {e}"),
                Event::Stopped(e) => panic!("client stopped: {e:?}"),
                _ => {}
            }
        }
    }
    async fn within(&mut self, limit: Duration, what: &str, done: impl Fn(&Self) -> bool) {
        let end = Instant::now() + limit;
        loop {
            self.take();
            if done(self) {
                return;
            }
            let left = end.saturating_duration_since(Instant::now());
            assert!(!left.is_zero(), "{what}: {}", self.rail());
            let _ = tokio::time::timeout(left, self.wake.notified()).await;
        }
    }
    async fn live(&mut self) {
        let limit = Duration::from_secs(20);
        self.within(limit, "connected", |w| w.live).await;
        self.lost = false;
    }
    async fn soon(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        self.within(SOON, what, done).await
    }
    /// The rail as text: each section with its channels, a voice channel with
    /// who sits there.
    fn rail(&self) -> String {
        let seated = &self.voice.as_ref().unwrap().members;
        let rooms = |section: Option<&String>| {
            let here = self.layout.rooms.iter();
            here.filter(|r| r.section_id.as_ref() == section)
                .map(|r| {
                    let mark = if r.kind == "voice" { "*" } else { "#" };
                    let people = seated.get(&r.id).into_iter().flatten();
                    let people: Vec<_> = people.map(|m| m.display_name.as_str()).collect();
                    let people = match people.is_empty() {
                        true => String::new(),
                        false => format!("({})", people.join(" ")),
                    };
                    format!(" {mark}{}{people}", r.name)
                })
                .collect::<String>()
        };
        let mut rail = rooms(None);
        for section in &self.layout.sections {
            rail += &format!(" [{}]{}", section.name, rooms(Some(&section.id)));
        }
        rail.trim_start().into()
    }
    async fn shows(&mut self, rail: &str) {
        self.soon(rail, |w| w.rail() == rail).await
    }
    fn names(&self) -> Vec<&str> {
        self.servers.iter().map(|s| s.name.as_str()).collect()
    }
}

/// The host's hand on the server the watcher looks at.
struct Hand<'a> {
    host: &'a Person,
    server: &'a str,
    /// The role everybody has who joined with an invite.
    everybody: String,
}
impl<'a> Hand<'a> {
    async fn of(world: &'a World) -> Self {
        let (host, server) = (&world.host, world.home.as_str());
        let members = host.call("GET", "/api/admin/members", server, json!(null));
        let members = members.await;
        let reader = members
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["user"]["id"] == world.reader.id.as_str())
            .unwrap();
        Self {
            host,
            server,
            everybody: reader["roleId"].as_str().unwrap().into(),
        }
    }
    async fn ask(&self, method: &str, path: &str, body: Value) -> Value {
        let path = format!("/api/admin/{path}");
        self.host.call(method, &path, self.server, body).await
    }
    async fn make(&self, name: &str, kind: &str, section: Option<&str>) -> String {
        let body = json!({"name":name,"kind":kind,"sectionId":section});
        id(&self.ask("POST", "channels", body).await)
    }
    async fn section(&self, name: &str) -> String {
        id(&self.ask("POST", "sections", json!({ "name": name })).await)
    }
    /// Takes the sight of a channel or section from everybody but the host's
    /// kind, or gives it back.
    async fn hide(&self, place: &str, hidden: bool) {
        let path = format!("{place}/permissions/{}", self.everybody);
        let deny = json!({"allow":[],"deny":["viewChannel"]});
        match hidden {
            true => self.ask("PUT", &path, deny).await,
            false => self.ask("DELETE", &path, json!(null)).await,
        };
    }
}
fn id(made: &Value) -> String {
    made["id"].as_str().unwrap().into()
}

/// A person at the hub, who can take a seat without any sound.
struct Seat(
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>,
);
impl Seat {
    async fn at(person: &Person, server: &str) -> Self {
        let origin = person.origin.replace("http://", "ws://");
        let mut request = format!("{origin}/hubs/app?serverId={server}")
            .into_client_request()
            .unwrap();
        let headers = request.headers_mut();
        headers.insert("cookie", person.cookie.clone());
        headers.insert("origin", person.origin.parse().unwrap());
        headers.insert("sec-websocket-protocol", "stellarr.v1".parse().unwrap());
        headers.insert("x-stellarr-client", "desktop-linux".parse().unwrap());
        let version = env!("CARGO_PKG_VERSION").parse().unwrap();
        headers.insert("x-stellarr-client-version", version);
        let (socket, _) = tokio_tungstenite::connect_async(request).await.unwrap();
        let mut seat = Self(socket);
        seat.until("ready").await;
        seat
    }
    async fn until(&mut self, kind: &str) {
        loop {
            let Some(Ok(Frame::Text(text))) = self.0.next().await else {
                panic!("the hub went away")
            };
            let frame: Value = serde_json::from_str(&text).unwrap();
            assert_ne!(frame["type"], "error", "{frame}");
            if frame["type"] == kind {
                return;
            }
        }
    }
    async fn call(&mut self, method: &str, args: Value) {
        let call = json!({"type":"call","id":1,"method":method,"args":args});
        self.0.send(Frame::text(call.to_string())).await.unwrap();
        self.until("result").await;
    }
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "uses a disposable loopback API"]
async fn what_others_do_to_the_channels_shows_at_once() {
    let world = world().await;
    let hand = Hand::of(&world).await;
    let mut watcher = Watcher::start(&world.server.origin, &world.password).await;
    let start = watcher.rail();

    // Made, one after another, in every kind.
    let tea = hand.make("tea", "text", None).await;
    watcher.shows(&format!("{start} #tea")).await;
    let lounge = hand.make("lounge", "voice", None).await;
    watcher.shows(&format!("{start} #tea *lounge")).await;
    let club = hand.section("Club").await;
    watcher.shows(&format!("{start} #tea *lounge [Club]")).await;
    let chess = hand.make("chess", "text", Some(&club)).await;
    watcher
        .shows(&format!("{start} #tea *lounge [Club] #chess"))
        .await;

    // Renamed.
    let named = |name: &str| json!({ "name": name });
    hand.ask("PATCH", &format!("channels/{tea}"), named("coffee"))
        .await;
    watcher
        .shows(&format!("{start} #coffee *lounge [Club] #chess"))
        .await;
    hand.ask("PATCH", &format!("channels/{lounge}"), named("terrace"))
        .await;
    hand.ask("PATCH", &format!("sections/{club}"), named("Board games"))
        .await;
    watcher
        .shows(&format!("{start} #coffee *terrace [Board games] #chess"))
        .await;
    let topic = json!({"topic":"Beans and mills"});
    hand.ask("PATCH", &format!("channels/{tea}"), topic).await;
    watcher
        .soon("the topic", |w| {
            let mut rooms = w.layout.rooms.iter();
            rooms.any(|r| r.id == tea && r.topic == "Beans and mills")
        })
        .await;

    // Reordered, and moved from one section to another.
    let staff = hand.section("Staff").await;
    let sections = json!({ "sectionIds": [&staff, &club] });
    hand.ask("PUT", "sections/order", sections).await;
    watcher
        .shows(&format!(
            "{start} #coffee *terrace [Staff] [Board games] #chess"
        ))
        .await;
    let mut ids: Vec<_> = watcher.layout.rooms.iter().map(|r| r.id.clone()).collect();
    ids.retain(|id| *id != chess);
    ids.insert(0, chess.clone());
    let order = json!({"channelIds":ids,"move":{"channelId":chess,"sectionId":null}});
    hand.ask("PUT", "channels/order", order).await;
    watcher
        .shows(&format!(
            "#chess {start} #coffee *terrace [Staff] [Board games]"
        ))
        .await;

    // Hidden and shown again: a channel, then a section with what is in it.
    hand.hide(&format!("channels/{tea}"), true).await;
    watcher
        .shows(&format!("#chess {start} *terrace [Staff] [Board games]"))
        .await;
    hand.hide(&format!("channels/{tea}"), false).await;
    watcher
        .shows(&format!(
            "#chess {start} #coffee *terrace [Staff] [Board games]"
        ))
        .await;
    let plans = hand.make("plans", "text", Some(&staff)).await;
    watcher
        .shows(&format!(
            "#chess {start} #coffee *terrace [Staff] #plans [Board games]"
        ))
        .await;
    hand.hide(&format!("sections/{staff}"), true).await;
    let without = format!("#chess {start} #coffee *terrace [Board games]");
    watcher.shows(&without).await;
    // What happens out of sight stays there.
    let secret = hand.make("secret", "text", Some(&staff)).await;
    hand.ask("PATCH", &format!("channels/{secret}"), named("secrets"))
        .await;
    world.host.post(&world.home, &secret, "between us").await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    watcher.take();
    assert_eq!(watcher.rail(), without);
    assert!(!watcher.counts.contains_key(&secret));
    // It comes with the sight of its section.
    hand.hide(&format!("sections/{staff}"), false).await;
    watcher
        .shows(&format!(
            "#chess {start} #coffee *terrace [Staff] #plans #secrets [Board games]"
        ))
        .await;

    // Deleted.
    for id in [&plans, &secret] {
        hand.ask("DELETE", &format!("channels/{id}"), json!(null))
            .await;
    }
    hand.ask("DELETE", &format!("sections/{staff}"), json!(null))
        .await;
    watcher.shows(&without).await;
    for place in [
        format!("channels/{tea}"),
        format!("channels/{lounge}"),
        format!("channels/{chess}"),
        format!("sections/{club}"),
    ] {
        hand.ask("DELETE", &place, json!(null)).await;
    }
    watcher.shows(&start).await;
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "uses a disposable loopback API"]
async fn who_sits_in_a_voice_channel_shows_at_once() {
    let world = world().await;
    let hand = Hand::of(&world).await;
    let mut watcher = Watcher::start(&world.server.origin, &world.password).await;
    let start = watcher.rail();
    let mut host = Seat::at(&world.host, &world.home).await;

    // A channel made just now, and entered before anybody else saw it.
    let lounge = hand.make("lounge", "voice", None).await;
    host.call("JoinVoice", json!([lounge])).await;
    watcher.shows(&format!("{start} *lounge(Host)")).await;
    let porch = hand.make("porch", "voice", None).await;
    watcher
        .shows(&format!("{start} *lounge(Host) *porch"))
        .await;
    host.call("JoinVoice", json!([porch])).await;
    watcher
        .shows(&format!("{start} *lounge *porch(Host)"))
        .await;
    // Something else changes, and the seats stay as they are.
    let name = json!({"name":"hall"});
    hand.ask("PATCH", &format!("channels/{lounge}"), name).await;
    watcher.shows(&format!("{start} *hall *porch(Host)")).await;
    // Hidden while somebody sits there, and back with them.
    hand.hide(&format!("channels/{porch}"), true).await;
    watcher.shows(&format!("{start} *hall")).await;
    hand.hide(&format!("channels/{porch}"), false).await;
    watcher.shows(&format!("{start} *hall *porch(Host)")).await;
    host.0.close(None).await.unwrap();
    watcher.shows(&format!("{start} *hall *porch")).await;
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "uses a disposable loopback API"]
async fn what_happened_behind_a_cut_line_shows_once_it_is_back() {
    let world = world().await;
    let hand = Hand::of(&world).await;
    let tea = hand.make("tea", "text", None).await;
    let gone = hand.make("gone", "text", None).await;
    let lounge = hand.make("lounge", "voice", None).await;
    let line = Line::to(&world.server).await;
    let mut watcher = Watcher::start(&line.origin, &world.password).await;
    let mut host = Seat::at(&world.host, &world.home).await;
    host.call("JoinVoice", json!([lounge])).await;
    watcher
        .soon("seated", |w| w.rail().contains("*lounge(Host)"))
        .await;

    line.up.send_replace(false);
    let limit = Duration::from_secs(20);
    watcher.within(limit, "the lost line", |w| w.lost).await;
    let club = hand.section("Club").await;
    hand.make("chess", "text", Some(&club)).await;
    let porch = hand.make("porch", "voice", None).await;
    host.call("JoinVoice", json!([porch])).await;
    let name = json!({"name":"coffee"});
    hand.ask("PATCH", &format!("channels/{tea}"), name).await;
    hand.ask("DELETE", &format!("channels/{gone}"), json!(null))
        .await;
    let invite = world
        .host
        .call("POST", "/api/admin/invites", &world.home, json!({}));
    let invite = invite.await["url"].as_str().unwrap().to_owned();
    let key = ("inviteCode", invite.rsplit('/').next().unwrap());
    Person::register(&world.server, "Newcomer", &world.password, key).await;
    line.up.send_replace(true);
    watcher.live().await;
    watcher
        .soon("what was missed", |w| {
            let rail = w.rail();
            rail.contains("#coffee *lounge *porch(Host) [Club] #chess") && !rail.contains("gone")
        })
        .await;
    // So does somebody who joined the server meanwhile.
    watcher
        .soon("the newcomer", |w| {
            w.members.iter().any(|name| name == "Newcomer")
        })
        .await;
    // The connection that came back hears of what happens next.
    hand.make("next", "text", None).await;
    watcher
        .soon("the next", |w| w.rail().contains("#next"))
        .await;
}

/// Also what a server of version 0.7.0 allows for, which says nothing of a
/// new channel itself.
#[tokio::test(flavor = "current_thread")]
#[ignore = "uses a disposable loopback API"]
async fn a_new_channel_counts_what_is_written_in_it() {
    let world = world().await;
    let mut watcher = Watcher::start(&world.server.origin, &world.password).await;
    // Written before anybody could have read it.
    let news = world.host.channel(&world.home, "news").await;
    let first = world.host.post(&world.home, &news, "one").await;
    watcher
        .soon("the first message", |w| {
            w.rail().contains("#news") && w.counts.get(&news) == Some(&1)
        })
        .await;
    world.host.post(&world.home, &news, "two").await;
    let two = |w: &Watcher| w.counts.get(&news) == Some(&2);
    watcher.soon("the second", two).await;
    // Another channel's coming takes none of that back.
    let more = world.host.channel(&world.home, "more").await;
    world.host.post(&world.home, &more, "three").await;
    watcher
        .soon("the other channel", |w| w.counts.get(&more) == Some(&1))
        .await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    watcher.take();
    assert!(two(&watcher), "{:?}", watcher.counts);
    let path = format!("/api/messages/{}", id(&first));
    let host = &world.host;
    host.call("DELETE", &path, &world.home, json!(null)).await;
    watcher
        .soon("the deleted one", |w| w.counts.get(&news) == Some(&1))
        .await;
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "uses a disposable loopback API"]
async fn the_list_of_servers_follows_what_happens_elsewhere() {
    let world = world().await;
    let (host, reader) = (&world.host, &world.reader);
    let mut watcher = Watcher::start(&world.server.origin, &world.password).await;
    let home = watcher.servers[0].name.clone();
    let make = async |name: &str| {
        let made = host.call("POST", "/api/servers", "", json!({ "name": name }));
        let server = id(&made.await);
        let invite = host.call("POST", "/api/admin/invites", &server, json!({}));
        let invite = invite.await["url"].as_str().unwrap().to_owned();
        (server, invite.rsplit('/').next().unwrap().to_owned())
    };

    // Joined in another session of the same account.
    let (crew, code) = make("Crew").await;
    let join = format!("/api/invites/{code}/join");
    reader.call("POST", &join, "", json!(null)).await;
    watcher
        .soon("joined", |w| w.names() == [&home, "Crew"])
        .await;

    // It takes another name and a picture.
    let name = json!({"name":"Crew of nine"});
    host.call("PATCH", "/api/admin/server", &crew, name).await;
    watcher
        .soon("renamed", |w| w.names() == [&home, "Crew of nine"])
        .await;
    let mut icon = std::io::Cursor::new(vec![]);
    image::DynamicImage::new_rgb8(64, 64)
        .write_to(&mut icon, image::ImageFormat::Png)
        .unwrap();
    let part = reqwest::multipart::Part::bytes(icon.into_inner())
        .file_name("icon.png")
        .mime_str("image/png")
        .unwrap();
    host.http
        .post(format!("{}/api/admin/server/icon", host.origin))
        .header("x-stellarr-server", &crew)
        .multipart(reqwest::multipart::Form::new().part("file", part))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    watcher
        .soon("its picture", |w| w.servers[1].icon_url.is_some())
        .await;

    // Removed from it, by way of another connection's server.
    let path = format!("/api/admin/members/{}", reader.id);
    host.call("DELETE", &path, &crew, json!(null)).await;
    watcher.soon("removed", |w| w.names() == [&home]).await;

    // The one that is open is deleted: the account goes on in its next.
    let (club, code) = make("Club").await;
    let join = format!("/api/invites/{code}/join");
    reader.call("POST", &join, "", json!(null)).await;
    watcher
        .soon("joined another", |w| w.names() == [&home, "Club"])
        .await;
    assert!(watcher.client.command(Command::Server(club.clone())));
    let limit = Duration::from_secs(20);
    watcher
        .within(limit, "the other server", |w| w.server == club && w.live)
        .await;
    host.call("DELETE", "/api/admin/server", &club, json!(null))
        .await;
    watcher
        .soon("home again", |w| {
            w.server == world.home && w.names() == [&home]
        })
        .await;
    watcher.live().await;
}
