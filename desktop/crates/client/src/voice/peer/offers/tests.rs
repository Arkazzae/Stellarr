//! A camera and a screen turned off and on in a call of real [`Peer`]s
//! through the media server's core, with signals that take their time, so that
//! offers cross. What another desktop is given is looked at, and what the
//! web makes of the same directory and states.
use super::*;
use std::collections::{HashSet, VecDeque};
use stellarr_media::core::{Core, CoreConfig};

const ROOM: &str = "00000000-0000-4000-8000-000000000001";
/// How long a signal takes through the hub, each way.
const SIGNAL: u64 = 20;
/// How long a change takes at most until everybody has it.
const SETTLED: u64 = 600;
/// How far apart a layer's pictures are.
const PICTURES: u64 = 100;

fn user(n: usize) -> String {
    format!("00000000-0000-4000-8000-{:012x}", n + 2)
}

/// What the web keeps of one person (webrtcRemoteMedia.ts), and which
/// sections it filed (webrtcSfuDirectory.ts).
#[derive(Default)]
struct Web {
    filed: HashMap<String, String>,
    video: HashSet<String>,
    said: [Option<String>; 2],
}
impl Web {
    fn directory(&mut self, tracks: &[Value]) {
        let listed: HashMap<String, String> = (tracks.iter())
            .filter(|t| t["kind"] == "video" && t["userId"] == user(0))
            .map(|t| {
                let text = |key: &str| t[key].as_str().unwrap().to_owned();
                (text("mid"), text("streamId"))
            })
            .collect();
        for (mid, stream) in &self.filed {
            if listed.get(mid) != Some(stream) {
                self.video.remove(stream);
            }
        }
        for (mid, stream) in &listed {
            if self.filed.get(mid) != Some(stream) {
                self.video.insert(stream.clone());
            }
        }
        self.filed = listed;
    }
    fn state(&mut self, said: [Option<String>; 2]) {
        for (old, new) in self.said.iter_mut().zip(said) {
            if *old != new
                && let Some(old) = old.take()
            {
                self.video.remove(&old);
            }
            *old = new;
        }
    }
    fn shows(&self) -> [bool; 2] {
        [0, 1].map(|i| (self.said[i].as_ref()).is_some_and(|id| self.video.contains(id)))
    }
}

struct Member {
    addr: SocketAddr,
    session: String,
    peer: Peer,
}

/// A picture somebody was given: when, to whom, whose, and of which run.
type Got = (u64, usize, (usize, Source), u8);

struct Call {
    core: Core,
    start: Instant,
    ms: u64,
    seq: u64,
    encrypted: bool,
    simulcast: bool,
    members: Vec<Member>,
    directory: Directory,
    /// Signals on their way to the media server and from it, by member.
    up: VecDeque<(u64, usize, &'static str, Value)>,
    down: VecDeque<(u64, usize, String, Value)>,
    /// What each member shows: the first everything, the others a camera at
    /// most.
    runs: Vec<Runs>,
    published: [Option<u64>; 2],
    web: Web,
    got: Vec<Got>,
    /// When the second member got a packet of the shared screen's sound.
    sounds: Vec<u64>,
    /// Offers of the media server that met one of a member's own.
    crossed: usize,
}
const SERVER: &str = "192.0.2.1:49000";

impl Call {
    fn new(encrypted: bool, simulcast: bool) -> Self {
        let core = Core::new(
            CoreConfig {
                candidates: vec![SERVER.parse().unwrap()],
                receive_label: None,
            },
            "test".into(),
        );
        let people = if encrypted { 2 } else { 3 };
        let seats: Vec<_> = (0..people)
            .map(|n| json!({"userId":user(n),"displayName":"Test","muted":false}))
            .collect();
        let mut directory = Directory::default();
        directory.receive(&json!({"name":"VoiceParticipantChanged","data":{"channelId":"room","sequence":1,"participants":seats}})).unwrap();
        let mut call = Self {
            core,
            start: Instant::now(),
            ms: 0,
            seq: 0,
            encrypted,
            simulcast,
            members: Vec::new(),
            directory,
            up: VecDeque::new(),
            down: VecDeque::new(),
            runs: vec![Runs::default(); people],
            published: [None; 2],
            web: Web::default(),
            got: Vec::new(),
            sounds: Vec::new(),
            crossed: 0,
        };
        for n in 0..people {
            let addr = format!("192.0.2.{}:45000", n + 2).parse().unwrap();
            let (mut peer, offer) = Peer::new(addr, call.start, simulcast).unwrap();
            peer.mixer = audio::Mixer::ungated();
            (peer.large, peer.listen) = (true, true);
            if encrypted {
                peer.encrypt(sframe::fixture(&user(n), &user(1 - n)))
                    .unwrap();
            }
            let session = call.core.create_session(call.start, ROOM, &user(n));
            let session = session.unwrap().session_id;
            call.up.push_back((SIGNAL, n, "offer", offer));
            call.members.push(Member {
                addr,
                session,
                peer,
            });
        }
        call.run(1_000);
        call
    }
    fn now(&self) -> Instant {
        self.start + Duration::from_millis(self.ms)
    }
    /// The first member's word on what they show.
    fn say(&mut self) {
        let [camera, screen] = self.published;
        let camera = camera.map(|run| Source::Camera.stream(run));
        let said = [camera, screen.map(|run| Source::Screen.stream(run))];
        let state = json!({"cameraStreamId":said[0],"screenStreamId":said[1]});
        self.web.state(said);
        self.told(0, &state)
    }
    /// Another member turns the camera on or off and says so.
    fn turn(&mut self, n: usize, run: Option<u64>) {
        self.runs[n][0] = run;
        let stream = run.map(|run| Source::Camera.stream(run));
        self.told(n, &json!({"cameraStreamId":stream}))
    }
    /// Everybody else is told what one member shows.
    fn told(&mut self, by: usize, state: &Value) {
        self.directory.receive(&json!({"name":"VoiceSignal","data":{"fromUserId":user(by),"kind":"state","protocolVersion":1,"payload":state.to_string()}})).unwrap();
        for n in (0..self.members.len()).filter(|n| *n != by) {
            let peer = &mut self.members[n].peer;
            if peer.refresh(&self.directory) {
                self.ask(n)
            }
        }
    }
    /// A viewer wants every picture there is, and the screen's sound.
    fn ask(&mut self, n: usize) {
        let peer = &mut self.members[n].peer;
        peer.wanted.clone_from(&peer.sources);
        peer.watching = (peer.sources.iter())
            .find(|t| t.source == Source::Screen)
            .cloned();
        peer.refresh(&self.directory);
        let list = peer.subscriptions();
        self.up
            .push_back((self.ms + SIGNAL, n, "subscriptions", list));
    }
    /// The first member turns the camera or the screen on or off, as the
    /// call does it: what goes off is said at once, and what comes on with
    /// its first picture.
    fn show(&mut self, source: Source, run: Option<u64>) {
        let i = usize::from(source == Source::Screen);
        self.runs[0][i] = run;
        if source == Source::Screen {
            self.runs[0][2] = run
        }
        if self.published[i].take().is_some() {
            self.say()
        }
    }
    fn signals(&mut self) {
        let now = self.now();
        while self.up.front().is_some_and(|s| s.0 <= self.ms) {
            let (_, n, kind, data) = self.up.pop_front().unwrap();
            let id = &self.members[n].session;
            let sdp = data["sdp"].as_str().unwrap_or_default();
            match kind {
                "offer" => self.core.offer(now, id, sdp).unwrap(),
                "answer" => {
                    // One to an offer taken back meanwhile is refused.
                    let number = data["negotiationId"].as_u64().unwrap();
                    let _ = self.core.answer(now, id, sdp, number);
                }
                _ => {
                    let list = |key: &str| {
                        serde_json::from_value::<Vec<String>>(data[key].clone()).unwrap_or_default()
                    };
                    let (mids, small) = (list("mids"), list("thumbnailMids"));
                    self.core
                        .set_camera_subscriptions(now, id, &mids, &small)
                        .unwrap()
                }
            }
        }
        for event in self.core.events(Some("test"), self.seq).events {
            self.seq = event.seq;
            let v = serde_json::to_value(&*event).unwrap();
            // A lost session's words reach nobody.
            if let Some(n) = (self.members.iter()).position(|m| m.session == v["sessionId"]) {
                let kind = v["kind"].as_str().unwrap().to_owned();
                self.down
                    .push_back((self.ms + SIGNAL, n, kind, v["payload"].clone()));
            }
        }
        while self.down.front().is_some_and(|s| s.0 <= self.ms) {
            let (_, n, kind, data) = self.down.pop_front().unwrap();
            let peer = &mut self.members[n].peer;
            self.crossed += usize::from(kind == "offer" && peer.offering());
            let tracks = data["tracks"].as_array().cloned();
            for (kind, reply) in peer.signal(&self.directory, &kind, data).unwrap() {
                if kind == "subscriptions" {
                    if n == 1 {
                        self.web.directory(tracks.as_ref().unwrap())
                    }
                    self.ask(n)
                } else {
                    self.up.push_back((self.ms + SIGNAL, n, kind, reply))
                }
            }
        }
    }
    /// The call's tick of one member.
    fn tick(&mut self, n: usize) {
        let (now, ms, runs) = (self.now(), self.ms, self.runs[n]);
        let member = &mut self.members[n];
        let peer = &mut member.peer;
        if let Some(offer) = peer.offer(runs) {
            self.up.push_back((ms + SIGNAL, n, "offer", offer));
        }
        if !peer.rtc.is_connected() {
            return;
        }
        let voice = peer.mixer.encode_frame(&mut [0.; audio::N], None, now);
        let voice = voice.unwrap();
        peer.send(ms, now, voice.clone(), false).unwrap();
        if runs[2].is_some() {
            peer.send(ms, now, voice, true).unwrap();
        }
        let mut went = [false; 2];
        let due = ms % PICTURES < 20;
        for (i, source) in [Source::Camera, Source::Screen].into_iter().enumerate() {
            let Some(run) = runs[i].filter(|_| due) else {
                continue;
            };
            let layers: &[_] = if self.simulcast {
                &[video::Layer::Thumb, video::Layer::Main]
            } else {
                &[video::Layer::Main]
            };
            for layer in layers {
                // A VP8 key frame's start, then the run.
                let mut data = vec![0x10, 0x02, 0x00, 0x9d, 0x01, 0x2a, 0x40, 0x01, 0xb4, 0x00];
                data.resize(300, run as u8);
                let picture = video::Encoded {
                    layer: *layer,
                    codec: Codec::Vp8,
                    data,
                    keyframe: true,
                    at_us: ms * 1_000,
                    simulcast: self.simulcast,
                };
                went[i] |= peer.video(source, picture, now).unwrap();
            }
        }
        if n == 0 && (0..2).any(|i| went[i] && self.published[i].is_none()) {
            for i in (0..2).filter(|i| went[*i]) {
                self.published[i] = runs[i]
            }
            self.say()
        }
    }
    fn media(&mut self) {
        let now = self.now();
        if self.core.poll_timeout().is_some_and(|t| t <= now) {
            self.core.handle_timeout(now);
        }
        for (n, member) in self.members.iter_mut().enumerate() {
            let peer = &mut member.peer;
            loop {
                let data = match peer.rtc.poll_output().unwrap() {
                    RtcOutput::Timeout(t) if peer.due(t) <= now => {
                        peer.look(now).unwrap();
                        continue;
                    }
                    RtcOutput::Timeout(_) => break,
                    RtcOutput::Transmit(t) => {
                        self.core.handle_datagram(now, member.addr, &t.contents);
                        continue;
                    }
                    RtcOutput::Event(RtcEvent::MediaData(data)) => data,
                    _ => continue,
                };
                let codec = data.params.spec().codec;
                let sound = codec == Codec::Opus;
                let found = if sound {
                    let track = peer.tracks.get(&*data.mid).cloned();
                    track.map(|(user, stream)| (user, stream.starts_with("screen"), Source::Screen))
                } else {
                    let track = peer.wanted.iter().find(|t| t.mid == *data.mid);
                    track.map(|t| (t.user.clone(), true, t.source))
                };
                let Some((from, shown, source)) = found else {
                    continue;
                };
                let plain = match &mut peer.crypto {
                    Some(session) => (session.open(&data.mid, &from, codec, &data.data))
                        .expect("every frame that is listed opens"),
                    None => data.data.to_vec(),
                };
                if !shown {
                    continue;
                }
                let from = (0..).find(|n| user(*n) == from).unwrap();
                if !sound {
                    let run = *plain.last().unwrap();
                    self.got.push((self.ms, n, (from, source), run))
                } else if n == 1 {
                    self.sounds.push(self.ms)
                }
            }
        }
        for t in self.core.take_outgoing() {
            let to = |m: &&mut Member| m.addr == t.destination;
            let Some(member) = self.members.iter_mut().find(to) else {
                continue;
            };
            let server = SERVER.parse().unwrap();
            let r = Receive::new(Protocol::Udp, server, member.addr, &t.contents).unwrap();
            let input = Input::Receive(now, r);
            if member.peer.rtc.accepts(&input) {
                member.peer.rtc.handle_input(input).unwrap();
            }
        }
    }
    fn run(&mut self, ms: u64) {
        for _ in 0..ms {
            self.signals();
            if self.ms.is_multiple_of(20) {
                for n in 0..self.members.len() {
                    self.tick(n)
                }
            }
            self.media();
            self.ms += 1;
        }
    }
    /// Lets the last change settle; from then on both see what is on, by its
    /// latest run, and nothing that is off.
    fn settle(&mut self, why: &str) {
        self.run(SETTLED);
        let from = self.ms;
        self.run(400);
        let on = [self.runs[0][0], self.runs[0][1]];
        let why = format!(
            "{why} at {} ms, encrypted {}, {on:?}",
            self.ms, self.encrypted
        );
        assert_eq!(self.web.shows(), on.map(|run| run.is_some()), "web: {why}");
        for (to, whose, run) in [
            (1, (0, Source::Camera), on[0]),
            (1, (0, Source::Screen), on[1]),
            (0, (1, Source::Camera), self.runs[1][0]),
        ] {
            let seen = (self.got.iter()).filter(|g| g.0 >= from && (g.1, g.2) == (to, whose));
            let seen: HashSet<_> = seen.map(|g| g.3).collect();
            let wanted: HashSet<_> = run.map(|run| run as u8).into_iter().collect();
            assert_eq!(seen, wanted, "{whose:?} to {to}: {why}");
        }
        let heard = self.sounds.iter().filter(|at| **at >= from).count();
        if on[1].is_some() {
            assert!(heard >= 15, "{heard} packets of the screen's sound: {why}")
        } else {
            assert_eq!(heard, 0, "the screen's sound: {why}")
        }
    }
}

/// Every kind of call: a channel's with one layer and with two, and an
/// encrypted one of two people.
fn each(test: fn(Call)) {
    for (encrypted, simulcast) in [(false, false), (false, true), (true, false)] {
        test(Call::new(encrypted, simulcast))
    }
}

#[test]
fn a_camera_and_a_screen_come_back_each_time() {
    use Source::{Camera, Screen};
    each(|mut call| {
        call.settle("nothing is on yet");
        for run in 1..4 {
            call.show(Camera, Some(run));
            call.settle("the camera is on");
            call.show(Camera, None);
            call.settle("the camera is off");
        }
        // The screen takes the section the camera left at the viewer's.
        for run in 1..4 {
            call.show(Screen, Some(run));
            call.settle("the screen is shared");
            if run == 2 {
                call.show(Camera, Some(10));
                call.settle("the camera joins the screen");
            }
            call.show(Screen, None);
            call.settle("the screen is off");
        }
        call.show(Camera, None);
        call.settle("nothing is on any more");
    })
}

#[test]
fn a_change_of_mind_waits_for_the_answer_and_the_last_word_counts() {
    use Source::{Camera, Screen};
    each(|mut call| {
        let mut run = 0;
        let mut next = || {
            run += 1;
            Some(run)
        };
        for pause in [1, 30, 70] {
            for last in [true, false] {
                call.show(Camera, next());
                call.settle("on");
                // Off, on, off, and on again.
                for on in [false, true, false, true, last] {
                    let run = if on { next() } else { None };
                    call.show(Camera, run);
                    call.run(pause);
                }
                call.settle("after a change of mind");
                call.show(Camera, None);
                call.run(SETTLED);
            }
        }
        // The two change at once, or one while the other's offer is out.
        for pause in [0, 10, 35] {
            call.show(Camera, next());
            call.run(pause);
            call.show(Screen, next());
            call.settle("both on");
            call.show(Screen, None);
            call.run(pause);
            call.show(Camera, next());
            call.settle("the camera over again while the screen goes");
            call.show(Camera, None);
            call.settle("both off");
        }
    })
}

#[test]
fn offers_that_cross_leave_both_sides_with_the_same() {
    each(|mut call| {
        for run in 1..30 {
            // Somebody else turns their camera on or off within the time a
            // signal takes, before or after this side does.
            let other = call.members.len() - 1;
            call.turn(other, (run % 2 == 1).then_some(run));
            call.run(run * 7 % (2 * SIGNAL));
            call.show(Source::Camera, (run % 3 != 0).then_some(run));
            call.run(run * 11 % (2 * SIGNAL));
            call.turn(1, (run % 4 > 1).then_some(run));
            call.settle("offers may have crossed");
        }
        assert!(call.crossed > 3, "only {} offers crossed", call.crossed);
    })
}

#[test]
fn a_new_session_says_what_is_on_when_it_begins() {
    use Source::{Camera, Screen};
    each(|mut call| {
        for (before, after, during) in [
            // On all along; turned on, or off, or over again while away; and
            // turned on again while the new session's offer is out.
            (Some(1), Some(1), Some(1)),
            (None, Some(2), Some(2)),
            (Some(3), None, None),
            (Some(4), Some(5), Some(5)),
            (Some(6), Some(6), Some(7)),
            (Some(8), None, Some(9)),
        ] {
            call.show(Camera, before);
            call.settle("before the session is lost");
            // An offer is out, and its answer never comes.
            call.show(Screen, Some(1));
            call.run(20);
            let (now, addr) = (call.now(), call.members[0].addr);
            call.core.delete_session(now, &call.members[0].session);
            call.members[0].session.clear();
            call.up.retain(|s| s.1 != 0);
            call.down.retain(|s| s.1 != 0);
            if after != before {
                call.show(Camera, None);
                call.show(Camera, after);
            }
            call.show(Screen, Some(2));
            let (runs, peer) = (call.runs[0], &mut call.members[0].peer);
            assert!(peer.offering() && peer.offer(runs).is_none());
            let offer = peer.renew(addr, now, runs).unwrap();
            let session = call.core.create_session(now, ROOM, &user(0));
            call.members[0].session = session.unwrap().session_id;
            call.up.push_back((call.ms + SIGNAL, 0, "offer", offer));
            call.run(10);
            if during != after {
                call.show(Camera, None);
                call.show(Camera, during);
            }
            call.run(1_000);
            call.settle("after the new session");
            call.show(Screen, None);
            call.show(Camera, None);
            call.settle("off after the new session");
        }
    })
}

#[test]
fn a_run_that_follows_at_once_is_withdrawn_first() {
    let mut offers = Offers::default();
    let mut say = |wanted: Runs| {
        let next = offers.next(wanted);
        if let Some(next) = next {
            (offers.offered, offers.carried) = (next, next)
        }
        next
    };
    assert_eq!(say([None; 3]), None);
    assert_eq!(say([Some(1), None, None]), Some([Some(1), None, None]));
    assert_eq!(say([Some(1), None, None]), None);
    // Another run of the camera, while a screen starts: the screen need not
    // wait for it.
    let both = [Some(2), Some(1), Some(1)];
    assert_eq!(say(both), Some([None, Some(1), Some(1)]));
    assert_eq!(say(both), Some(both));
    assert_eq!(say([None; 3]), Some([None; 3]));
}
