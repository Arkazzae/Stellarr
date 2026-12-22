//! A private call while the other person is away: a hub on loopback says who
//! is there, and a real media server would pass on whatever the call sends.
use super::*;
use crate::voice::tests::reseat::{Call, Ws, against, answer, no_keys, say};
use stellarr_media::{
    config::Config,
    server::{self, Server},
};

const SECRET: &str = "disposable-media-control";
const ROOM: &str = "00000000-0000-4000-8000-000000000001";
const ME: &str = "00000000-0000-4000-8000-000000000002";
const THEM: &str = "00000000-0000-4000-8000-000000000003";

struct Media {
    server: Server,
    client: reqwest::Client,
    seq: u64,
}
impl Media {
    async fn start() -> Self {
        let config = Config::from_lookup(|k| match k {
            "STELLARR_MEDIA_BIND" | "STELLARR_MEDIA_CONTROL_BIND" => Some("127.0.0.1:0".into()),
            "STELLARR_MEDIA_CONTROL_SECRET" => Some(SECRET.into()),
            _ => None,
        });
        Self {
            server: server::start(config.unwrap()).await.unwrap(),
            client: reqwest::Client::builder().no_proxy().build().unwrap(),
            seq: 0,
        }
    }
    async fn ask(&self, request: reqwest::RequestBuilder) -> reqwest::Response {
        let answer = request.bearer_auth(SECRET).send().await.unwrap();
        answer.error_for_status().unwrap()
    }
    async fn post(&self, path: &str, body: &Value) -> reqwest::Response {
        let url = format!("http://{}/v1/sessions{path}", self.server.control_addr());
        self.ask(self.client.post(url).json(body)).await
    }
    async fn session(&self, user: &str) -> String {
        let made = self.post("", &json!({"roomId":ROOM,"userId":user})).await;
        let made: Value = made.json().await.unwrap();
        made["sessionId"].as_str().unwrap().to_owned()
    }
    async fn end(&self, session: &str) {
        let url = format!(
            "http://{}/v1/sessions/{session}",
            self.server.control_addr()
        );
        self.ask(self.client.delete(url)).await;
    }
    async fn events(&mut self) -> Vec<Value> {
        let (addr, epoch) = (self.server.control_addr(), self.server.epoch());
        let url = format!("http://{addr}/v1/events?epoch={epoch}&after={}", self.seq);
        let mut told: Value = self.ask(self.client.get(url)).await.json().await.unwrap();
        let Value::Array(events) = told["events"].take() else {
            panic!()
        };
        if let Some(last) = events.last() {
            self.seq = last["seq"].as_u64().unwrap();
        }
        events
    }
}

/// Who is seated in the conversation, by a list newer than any before it.
fn seated(sequence: u32, people: &[&str]) -> Value {
    let people: Vec<_> = (people.iter())
        .map(|id| json!({"userId":id,"displayName":"Test","muted":false}))
        .collect();
    json!({"type":"event","name":"VoiceParticipantChanged","data":{"channelId":"dm","sequence":sequence,"participants":people}})
}
fn plain_state(from: &str) -> Value {
    let payload = json!({"encrypted":false}).to_string();
    json!({"type":"event","name":"VoiceSignal","data":{"channelId":"dm","fromUserId":from,"kind":"state","protocolVersion":1,"payload":payload}})
}

/// The call under test, the hub's end of it, and the other person's own
/// connection to the media server, which stays all along and counts what it
/// is given.
struct Pair {
    call: Call,
    channel: &'static str,
    /// What the hub was asked, by name, and whether it refuses new sessions.
    asked: Vec<String>,
    refuses: bool,
    ws: Ws,
    media: Media,
    mine: String,
    theirs: String,
    peer: Peer,
    directory: Directory,
    udp: UdpSocket,
    heard: usize,
}
impl Pair {
    async fn begin(call: Call) -> Self {
        let media = Media::start().await;
        let mut ws = call.greet().await;
        say(&mut ws, json!({"type":"ready"})).await;
        let channel = call.ui.direct().map_or("room", |_| "dm");
        if channel == "room" {
            answer(&mut ws, "GetRtcClock", json!(board::now_ms())).await;
        }
        assert_eq!(answer(&mut ws, "JoinVoice", Value::Null).await, channel);
        let mine = media.session(ME).await;
        answer(&mut ws, "OpenMediaSession", json!({"sessionId":mine})).await;
        answer(&mut ws, "SendVoiceSignal", Value::Null).await;
        let theirs = media.session(THEM).await;
        let udp = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let local = udp.local_addr().unwrap();
        let (peer, offer) = Peer::new(local, Instant::now(), false).unwrap();
        media.post(&format!("/{theirs}/offer"), &offer).await;
        let mut directory = Directory::new(ME.into(), false);
        directory.receive(&seated(1, &[ME, THEM])).unwrap();
        directory.receive(&plain_state(ME)).unwrap();
        Self {
            call,
            channel,
            asked: Vec::new(),
            refuses: false,
            ws,
            media,
            mine,
            theirs,
            peer,
            directory,
            udp,
            heard: 0,
        }
    }
    async fn say(&mut self, frame: Value) {
        say(&mut self.ws, frame).await
    }
    fn note(&mut self, frame: &Message) -> Option<Value> {
        let Message::Text(text) = frame else {
            return None;
        };
        let asked: Value = serde_json::from_str(text).unwrap();
        let name = asked["method"].as_str().unwrap();
        self.asked.push(name.to_owned());
        Some(asked)
    }
    /// What the hub is asked goes to the media server, and its events back.
    async fn request(&mut self, frame: Message) {
        let Some(asked) = self.note(&frame) else {
            return;
        };
        if asked["method"] == "SendMediaSignal" {
            let signal = &asked["args"][0];
            let kind = signal["kind"].as_str().unwrap();
            let body = serde_json::from_str(signal["payload"].as_str().unwrap()).unwrap();
            self.media
                .post(&format!("/{}/{kind}", self.mine), &body)
                .await;
        }
        let mut value = Value::Null;
        if asked["method"] == "OpenMediaSession" {
            if self.refuses {
                let refused = json!({"type":"error","id":asked["id"],"code":"refused","message":"Voice is not available."});
                return self.say(refused).await;
            }
            self.mine = self.media.session(ME).await;
            value = json!({"sessionId":self.mine});
        }
        let id = &asked["id"];
        self.say(json!({"type":"result","id":id,"value":value}))
            .await;
    }
    async fn events(&mut self) {
        for event in self.media.events().await {
            let kind = event["kind"].as_str().unwrap();
            if event["sessionId"] == self.mine {
                let payload = event["payload"].to_string();
                self.say(json!({"type":"event","name":"MediaSignal","data":{"channelId":self.channel,"sessionId":self.mine,"protocolVersion":1,"kind":kind,"payload":payload}})).await;
            } else {
                let payload = event["payload"].clone();
                let replies = self.peer.signal(&self.directory, kind, payload).unwrap();
                for (kind, body) in replies {
                    self.media
                        .post(&format!("/{}/{kind}", self.theirs), &body)
                        .await;
                }
            }
        }
    }
    async fn listen(&mut self) {
        let mut buf = [0; 4096];
        let local = self.udp.local_addr().unwrap();
        while let Ok((n, source)) = self.udp.try_recv_from(&mut buf) {
            let packet = Receive::new(Protocol::Udp, source, local, &buf[..n]).unwrap();
            let input = Input::Receive(Instant::now(), packet);
            self.peer.rtc.handle_input(input).unwrap();
        }
        loop {
            match self.peer.rtc.poll_output().unwrap() {
                RtcOutput::Timeout(at) if at <= Instant::now() => {
                    let input = Input::Timeout(Instant::now());
                    self.peer.rtc.handle_input(input).unwrap()
                }
                RtcOutput::Timeout(_) => break,
                RtcOutput::Transmit(t) if t.proto == Protocol::Udp => {
                    self.udp.send_to(&t.contents, t.destination).await.unwrap();
                }
                RtcOutput::Event(RtcEvent::MediaData(_)) => self.heard += 1,
                _ => {}
            }
        }
    }
    /// Lets everything run until `done`, for `most` at the longest; whether
    /// it came to that. The call may not end meanwhile.
    async fn run(&mut self, most: u64, done: impl Fn(&Self) -> bool) -> bool {
        let end = Instant::now() + Duration::from_millis(most);
        let mut polled = Instant::now();
        while Instant::now() < end {
            if done(self) {
                return true;
            }
            tokio::select! {
                frame = self.ws.next() => {
                    let frame = frame.expect("the call left the hub").unwrap();
                    self.request(frame).await
                }
                Some(Event::Voice(update)) = self.call.updates.recv() => {
                    assert!(!matches!(update, Update::Failed(..)), "{update:?}");
                    self.call.ui.update(update);
                }
                _ = tokio::time::sleep(Duration::from_millis(5)) => {}
            }
            self.listen().await;
            if polled.elapsed() > Duration::from_millis(30) {
                polled = Instant::now();
                self.events().await;
            }
        }
        done(self)
    }
    /// Whether the other person's connection is given anything in the next
    /// while, longer than the silence between two packets of a quiet seat.
    async fn hears(&mut self) -> bool {
        // What was on its way when the seats changed has come by then.
        self.run(200, |_| false).await;
        self.heard = 0;
        self.run(1_200, |pair| pair.heard > 0).await
    }
}

#[tokio::test]
async fn a_private_call_waits_for_the_other_person_and_sends_nothing_meanwhile() {
    against(dial, no_keys, |call, _ends, _| async move {
        let mut pair = Pair::begin(call).await;
        pair.say(seated(1, &[ME])).await;
        let up = |pair: &Pair| pair.call.ui.connected && pair.peer.rtc.is_connected();
        assert!(pair.run(4_000, up).await);
        // It rings: the microphone is on and goes to nobody.
        assert!(!pair.call.ui.muted);
        assert!(!pair.hears().await);
        // Seated, they have yet to say whether they encrypt.
        pair.say(seated(2, &[ME, THEM])).await;
        assert!(!pair.hears().await);
        pair.say(plain_state(THEM)).await;
        assert!(pair.hears().await);
        // They leave: the call stays, and its sound no longer goes out.
        pair.say(seated(3, &[ME])).await;
        assert!(!pair.hears().await);
        assert_eq!(pair.call.ui.direct(), Some("dm"));
        assert!(pair.call.ui.connected && !pair.call.ui.muted);
        // What they said of themselves went with them.
        pair.say(seated(4, &[ME, THEM])).await;
        pair.say(plain_state(THEM)).await;
        assert!(pair.hears().await);
        let declined = json!({"channelId":"dm","byUserId":THEM});
        pair.say(json!({"type":"event","name":"DirectCallDeclined","data":declined}))
            .await;
        assert_eq!(pair.call.ended().await, LOST);
    })
    .await
}

fn dial(ui: &mut Controller) {
    ui.call("dm", "Mira", THEM, false)
}
fn room(ui: &mut Controller) {
    ui.select(Some(0))
}

#[tokio::test]
async fn a_goodbye_from_the_media_server_costs_the_session_and_not_the_call() {
    against(dial, no_keys, |call, _ends, _| async move {
        let mut pair = Pair::begin(call).await;
        pair.say(seated(1, &[ME, THEM])).await;
        pair.say(plain_state(THEM)).await;
        let up = |pair: &Pair| pair.call.ui.connected && pair.peer.rtc.is_connected();
        assert!(pair.run(4_000, up).await);
        assert!(pair.hears().await);
        pair.asked.clear();
        // The hub says nothing of it, as while it is away or still on its way.
        let ended = pair.mine.clone();
        pair.media.end(&ended).await;
        assert!(pair.run(4_000, |pair| pair.mine != ended).await);
        pair.heard = 0;
        assert!(pair.run(10_000, |pair| pair.heard > 0).await);
        // On the seat it has: only taking one is a join, with its sound and
        // its line for the others.
        assert!(!pair.asked.iter().any(|name| name == "JoinVoice"));
    })
    .await
}

#[tokio::test]
async fn a_goodbye_ahead_of_the_servers_word_brings_nobody_back() {
    // The server ends a seat's media and says why, in either order. The next
    // session waits its pause, 2 to 3 s outside the tests, and the word that
    // comes meanwhile ends the call as if it had come first.
    const HOUR: Duration = Duration::from_secs(3600);
    TEST_PAUSE.set(Some(HOUR));
    let word = |name: &str, data: Value| json!({"type":"event","name":name,"data":data});
    let kicked = json!({"channelId":"room"});
    let revoked = json!({"channelId":"room","reason":"access-revoked"});
    let declined = json!({"channelId":"dm","byUserId":THEM});
    type Joins = fn(&mut Controller);
    let ends: [(Joins, Value, &str); 4] = [
        (room, word("VoiceChannelKicked", kicked.clone()), KICKED),
        (room, word("VoiceChannelKicked", revoked), REVOKED),
        (room, word("VoiceSessionReplaced", kicked), REPLACED),
        (dial, word("DirectCallDeclined", declined), LOST),
    ];
    for (join, word, why) in ends {
        against(join, no_keys, |call, _ends, _| async move {
            let mut pair = Pair::begin(call).await;
            assert!(pair.run(4_000, |pair| pair.call.ui.connected).await);
            // With its microphone open, whose next packet finds no way out.
            pair.run(200, |_| false).await;
            pair.asked.clear();
            let ended = pair.mine.clone();
            pair.media.end(&ended).await;
            assert!(pair.run(4_000, |pair| pair.call.ui.unsteady()).await);
            assert!(GIVEN_PAUSE.get() >= HOUR);
            pair.run(200, |_| false).await;
            pair.say(word).await;
            assert_eq!(pair.call.ended().await, why);
            pair.call.stays_away().await;
            // Nor did it ask for anything on its way out.
            while let Some(Ok(frame)) = pair.ws.next().await {
                pair.note(&frame);
            }
            assert!(pair.asked.is_empty(), "{:?}", pair.asked);
        })
        .await
    }
    TEST_PAUSE.set(None);
}

#[tokio::test]
async fn a_moved_call_is_up_again_at_once_and_heard_in_the_other_room() {
    // Also when the media server's goodbye came first and the next session
    // was to wait its pause.
    TEST_PAUSE.set(Some(Duration::from_secs(3600)));
    for goodbye in [false, true] {
        against(room, no_keys, |call, _ends, _| async move {
            let mut pair = Pair::begin(call).await;
            let up = |pair: &Pair| pair.call.ui.connected && pair.peer.rtc.is_connected();
            assert!(pair.run(4_000, up).await);
            assert!(pair.hears().await);
            let opened = crate::voice::audio::stand_in::opened();
            let before = pair.mine.clone();
            if goodbye {
                pair.media.end(&before).await;
                assert!(pair.run(4_000, |pair| pair.call.ui.unsteady()).await);
            }
            pair.asked.clear();
            let moved = json!({"fromChannelId":"room","toChannelId":"other"});
            pair.say(json!({"type":"event","name":"VoiceChannelMoved","data":moved}))
                .await;
            pair.channel = "other";
            assert!(pair.run(4_000, |pair| !pair.asked.is_empty()).await);
            // The server ends the last room's session with the seat there.
            if !goodbye {
                pair.media.end(&before).await;
            }
            // The window hears of the move after the hub: until then it shows
            // the last room's connection.
            let there = |pair: &Pair| {
                let ui = &pair.call.ui;
                ui.current == Some(1) && ui.connected && pair.mine != before
            };
            assert!(pair.run(10_000, there).await);
            assert!(!pair.call.ui.unsteady() && !pair.call.ui.muted);
            assert!(pair.hears().await);
            assert_eq!(pair.asked[0], "JoinVoice");
            for once in ["JoinVoice", "OpenMediaSession"] {
                assert_eq!(pair.asked.iter().filter(|name| *name == once).count(), 1);
            }
            assert_eq!(crate::voice::audio::stand_in::opened(), opened);
        })
        .await
    }
    TEST_PAUSE.set(None);
}

#[tokio::test]
async fn a_goodbye_and_no_session_after_it_is_told_and_not_tried_for_ever() {
    against(room, no_keys, |call, _ends, _| async move {
        let mut pair = Pair::begin(call).await;
        assert!(pair.run(4_000, |pair| pair.call.ui.connected).await);
        // What it asks for once it is up goes to the session that still is.
        pair.run(200, |_| false).await;
        (pair.refuses, pair.asked) = (true, Vec::new());
        let ended = pair.mine.clone();
        pair.media.end(&ended).await;
        // Three openings in a row, as on the web, whose notice then offers
        // to join again while the seat stays.
        assert!(pair.run(10_000, |pair| pair.call.ui.media_lost()).await);
        pair.run(1_000, |_| false).await;
        assert_eq!(pair.asked, ["OpenMediaSession"; 3]);
        let problem = pair.call.ui.problem.clone().unwrap();
        assert_eq!(problem.message, crate::voice::problem::MEDIA_LOST);
        assert_eq!(pair.call.ui.current, Some(0));
    })
    .await
}
