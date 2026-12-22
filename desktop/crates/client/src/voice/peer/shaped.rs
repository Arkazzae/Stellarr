//! A call over an uplink of a set rate, delay and loss, in simulated time:
//! a real [`Peer`] and the media server's core with a link between them
//! that queues, delays and drops as a home connection does. The voice is
//! real Opus; the pictures are the bytes a constant-bitrate encoder would
//! give, held by the limits the call sets.
use super::*;
use std::collections::VecDeque;
use stellarr_media::core::{Core, CoreConfig};
use video::{Encoded, Layer, Limit, Plan, allocator::Sending, profile::Profile};

const ROOM: &str = "00000000-0000-4000-8000-000000000001";
/// One way, each way, unless a run has another.
const DELAY: Duration = Duration::from_millis(20);
/// What the link holds before it drops, as time at its rate.
const BUFFER: Duration = Duration::from_millis(300);
/// IPv4 and UDP around each datagram.
const HEADERS: usize = 28;

/// What the link carries from a second on: bits a second, 0 for no limit,
/// and the part it loses.
type Step = (u64, u64, f64);

/// From one second to another.
type Span = (u64, u64);

/// What a datagram from the sender carries.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// The voice, with the millisecond it was handed to the connection.
    Voice(u64),
    Layer(Layer),
    /// Resends and padding.
    Resend,
    Other,
}

struct Link {
    steps: Vec<Step>,
    delay: Duration,
    free: Instant,
    flight: VecDeque<(Instant, Kind, Vec<u8>)>,
    random: u64,
}
impl Link {
    /// Whether the link takes the datagram.
    fn send(&mut self, start: Instant, now: Instant, kind: Kind, data: Vec<u8>) -> bool {
        let at = now.duration_since(start).as_secs();
        let (_, rate, loss) = *self.steps.iter().rfind(|s| s.0 <= at).unwrap();
        self.random ^= self.random << 13;
        self.random ^= self.random >> 7;
        self.random ^= self.random << 17;
        let begin = self.free.max(now);
        if ((self.random % 1_000_000) as f64) < loss * 1e6 || (rate > 0 && begin - now > BUFFER) {
            return false;
        }
        let bits = (data.len() + HEADERS) as f64 * 8.;
        let took = if rate > 0 { bits / rate as f64 } else { 0. };
        self.free = begin + Duration::from_secs_f64(took);
        self.flight.push_back((self.free + self.delay, kind, data));
        true
    }
}

/// One layer's encoder, as the capture runs it.
struct Coder {
    layer: Layer,
    profile: Profile,
    limit: Limit,
    /// When it takes its next picture.
    next: u64,
    key: bool,
    last_key: Option<u64>,
    /// Bits spent beyond the average, paid back by the pictures after.
    debt: f64,
    pictures: usize,
}
impl Coder {
    fn new(layer: Layer, profile: Profile, ms: u64) -> Self {
        Self {
            layer,
            profile,
            limit: Limit::default(),
            next: ms + 200,
            key: true,
            last_key: None,
            debt: 0.,
            pictures: 0,
        }
    }
    fn hold(&mut self, limit: Limit, ms: u64) {
        let of = |l: Limit| (l.max_height, l.max_bitrate);
        if of(limit) != of(self.limit) {
            // Another encoder, which starts on a key frame.
            (self.key, self.last_key, self.debt) = (true, None, 0.);
            self.next = self.next.max(ms + 100);
        }
        self.key |= self.limit.paused && !limit.paused;
        self.limit = limit;
    }
    fn picture(&mut self, ms: u64, simulcast: bool) -> Option<Encoded> {
        if self.limit.paused || ms < self.next {
            return None;
        }
        let fps = self.limit.max_fps.unwrap_or(self.profile.fps);
        self.next = ms.max(self.next) + 1_000 / u64::from(fps);
        let rate = self.limit.max_bitrate.unwrap_or(self.profile.bitrate);
        let average = f64::from(rate) / f64::from(fps);
        let key = self.key && self.last_key.is_none_or(|t| ms - t >= 250);
        // libwebrtc's bound on a key frame, in average pictures.
        let bits = if key {
            (self.key, self.last_key) = (false, Some(ms));
            average * f64::from((3 * fps).max(30)) / if self.pictures == 0 { 10. } else { 15. }
        } else {
            let wobble = [1.1, 0.9, 1.05, 0.95][self.pictures % 4];
            (average * wobble - (self.debt / f64::from(fps) * 2.).max(0.)).max(average * 0.3)
        };
        self.debt += bits - average;
        self.pictures += 1;
        // The start of a VP8 key frame or of another, the layer at the end.
        let mut data = if key {
            vec![0x10, 0x02, 0x00, 0x9d, 0x01, 0x2a, 0x40, 0x01, 0xb4, 0x00]
        } else {
            vec![0x11, 0x02, 0x00]
        };
        data.resize((bits / 8.) as usize, 0x55);
        data.push(self.layer as u8);
        Some(Encoded {
            layer: self.layer,
            codec: Codec::Vp8,
            data,
            keyframe: key,
            at_us: ms * 1_000,
            simulcast,
        })
    }
}

/// What a run came to.
struct Run {
    /// When each voice packet was spoken and when the media server got it.
    voice: Vec<(u64, Option<u64>)>,
    /// Bytes handed to the link, by second: voice, main, thumb, resends and
    /// padding, the rest.
    sent: Vec<[usize; 5]>,
    /// When the viewer got each picture, and of which layer.
    seen: Vec<(u64, Layer)>,
    limits: Vec<(u64, Layer, Limit)>,
    /// Bytes of Opus the voice came to, by second, and when it was given
    /// another rate, in bits a second.
    coded: Vec<usize>,
    rates: Vec<(u64, i32)>,
    /// How often the sender was handed the time.
    looks: u64,
}

/// One member sends its voice, and its camera in the seconds given; another
/// watches it large.
fn run(steps: &[Step], seconds: u64, camera: &[Span], simulcast: bool) -> Run {
    run_over(DELAY, (0, false), steps, seconds, camera, simulcast)
}
/// The same with another delay and voice: the choice of its quality, and
/// whether the call is encrypted.
fn run_over(
    delay: Duration,
    (quality, encrypted): (u8, bool),
    steps: &[Step],
    seconds: u64,
    camera: &[Span],
    simulcast: bool,
) -> Run {
    let server: SocketAddr = "192.0.2.1:49000".parse().unwrap();
    let mut core = Core::new(
        CoreConfig {
            candidates: vec![server],
            receive_label: None,
        },
        "test".into(),
    );
    let start = Instant::now();
    let user = |n: usize| format!("00000000-0000-4000-8000-{n:012x}");
    let mut peers = Vec::new();
    for n in 2..4 {
        let client: SocketAddr = format!("192.0.2.{n}:45000").parse().unwrap();
        let session = core.create_session(start, ROOM, &user(n)).unwrap();
        let (mut peer, offer) = Peer::new(client, start, simulcast).unwrap();
        peer.mixer = audio::Mixer::ungated_at(quality);
        if encrypted {
            peer.encrypt(sframe::fixture(&user(n), &user(5 - n)))
                .unwrap();
        }
        peer.large = true;
        let sdp = offer["sdp"].as_str().unwrap();
        core.offer(start, &session.session_id, sdp).unwrap();
        peers.push((client, session.session_id, peer));
    }
    let mut directory = Directory::default();
    directory.receive(&json!({"name":"VoiceParticipantChanged","data":{"channelId":"room","sequence":1,"participants":(2..4).map(|n|json!({"userId":user(n),"displayName":"Test","muted":false})).collect::<Vec<_>>()}})).unwrap();
    let plan = Plan {
        main: video::profile::preset(Source::Camera, 0),
        thumb: simulcast.then(|| video::profile::thumb(Source::Camera)),
        codec: Codec::Vp8,
    };
    let mut link = Link {
        steps: steps.to_vec(),
        delay,
        free: start,
        flight: VecDeque::new(),
        random: 0x9E37_79B9_7F4A_7C15,
    };
    let mut down: VecDeque<(Instant, usize, Vec<u8>)> = VecDeque::new();
    let mut out = Run {
        voice: Vec::new(),
        sent: vec![[0; 5]; seconds as usize],
        seen: Vec::new(),
        limits: Vec::new(),
        coded: vec![0; seconds as usize],
        rates: Vec::new(),
        looks: 0,
    };
    let mut coders: Vec<Coder> = Vec::new();
    let mut spoken: VecDeque<u64> = VecDeque::new();
    let (mut seq, mut phase, mut link_due) = (0, 0u64, start);
    for ms in 0..seconds * 1_000 {
        let now = start + Duration::from_millis(ms);
        for e in core.events(Some("test"), seq).events {
            seq = e.seq;
            let v = serde_json::to_value(&*e).unwrap();
            let (_, id, peer) = peers.iter_mut().find(|p| p.1 == v["sessionId"]).unwrap();
            let kind = v["kind"].as_str().unwrap();
            for (kind, data) in peer.signal(&directory, kind, v["payload"].clone()).unwrap() {
                if kind == "answer" {
                    let (sdp, n) = (&data["sdp"], &data["negotiationId"]);
                    let (sdp, n) = (sdp.as_str().unwrap(), n.as_u64().unwrap());
                    core.answer(now, id, sdp, n).unwrap();
                    continue;
                }
                peer.wanted = peer.sources.clone();
                let wants = peer.subscriptions();
                let list = |key: &str| {
                    serde_json::from_value::<Vec<String>>(wants[key].clone()).unwrap_or_default()
                };
                let (mids, small) = (list("mids"), list("thumbnailMids"));
                core.set_camera_subscriptions(now, id, &mids, &small)
                    .unwrap()
            }
        }
        while link.flight.front().is_some_and(|f| f.0 <= now) {
            let (_, kind, data) = link.flight.pop_front().unwrap();
            if let Kind::Voice(at) = kind {
                out.voice.push((at, Some(ms)));
            }
            core.handle_datagram(now, peers[0].0, &data);
        }
        while down.front().is_some_and(|f| f.0 <= now) {
            let (_, n, data) = down.pop_front().unwrap();
            let (addr, _, peer) = &mut peers[n];
            let r = Receive::new(Protocol::Udp, server, *addr, &data).unwrap();
            peer.rtc.handle_input(Input::Receive(now, r)).unwrap();
        }
        if core.poll_timeout().is_some_and(|t| t <= now) {
            core.handle_timeout(now);
        }
        // The call's tick.
        let (_, id, sender) = &mut peers[0];
        if ms % 20 == 0 && sender.rtc.is_connected() {
            // A voice: harmonics of 140 Hz, louder and softer four times a
            // second, that speaks for eight seconds and pauses for four.
            let mut pcm = [0.; audio::N];
            for x in &mut pcm {
                let t = phase as f32 / 48_000. * std::f32::consts::TAU;
                phase += 1;
                let tone = |h: u8| (t * 140. * f32::from(h)).sin() / f32::from(h);
                *x = (0.05 + 0.1 * (t * 4.).sin().abs()) * (1..12).map(tone).sum::<f32>();
            }
            // An encrypted call sends its silence too, in packets as large.
            let speaks = ms / 1_000 % 12 < 8;
            if !speaks {
                pcm = [0.; audio::N]
            }
            if (speaks || encrypted)
                && let Some(packet) = sender.mixer.encode_frame(&mut pcm, None, now)
            {
                out.coded[ms as usize / 1_000] += packet.len();
                spoken.push_back(ms);
                sender.send(ms, now, packet, false).unwrap();
            }
            let rate = sender.mixer.voice_rate();
            if out.rates.last().is_none_or(|r| r.1 != rate) {
                out.rates.push((ms, rate))
            }
            let on = camera
                .iter()
                .position(|c| (c.0..c.1).contains(&(ms / 1_000)));
            if on.is_none() {
                coders.clear()
            } else if coders.is_empty() {
                coders.push(Coder::new(Layer::Main, plan.main, ms));
                coders.extend(plan.thumb.map(|p| Coder::new(Layer::Thumb, p, ms)));
            }
            let shown = on.map(|run| run as u64);
            if let Some(offer) = sender.offer([shown, None, None]) {
                let stream = shown.map(|run| Source::Camera.stream(run));
                let state = json!({"cameraStreamId":stream}).to_string();
                directory.receive(&json!({"name":"VoiceSignal","data":{"fromUserId":user(2),"kind":"state","protocolVersion":1,"payload":state}})).unwrap();
                core.offer(now, id, offer["sdp"].as_str().unwrap()).unwrap()
            }
            for coder in &mut coders {
                if let Some(picture) = coder.picture(ms, simulcast) {
                    sender.video(Source::Camera, picture, now).unwrap();
                }
            }
            let camera = on.map(|id| Sending {
                id,
                plan: &plan,
                sound: false,
            });
            for Change { layer, limit, .. } in sender.share_uplink(now, [camera, None]) {
                out.limits.push((ms, layer, limit));
                let coder = coders.iter_mut().find(|c| c.layer == layer).unwrap();
                coder.hold(limit, ms);
            }
        }
        // Which stream is which: a layer's changes with its limits.
        let (mic, camera) = (sender.mic, sender.camera);
        let mut direct = sender.rtc.direct_api();
        let voice = direct.stream_tx_by_mid(mic, None).map(|s| *s.ssrc());
        let layers = [Layer::Main, Layer::Thumb].map(|layer| {
            let rid = simulcast.then(|| layer.rid().into());
            let stream = direct.stream_tx_by_mid(camera, rid)?;
            Some((*stream.ssrc(), layer))
        });
        for (n, (addr, _, peer)) in peers.iter_mut().enumerate() {
            loop {
                match peer.rtc.poll_output().unwrap() {
                    RtcOutput::Timeout(t) if peer.due(t) <= now => {
                        out.looks += u64::from(n == 0);
                        peer.look(now).unwrap()
                    }
                    RtcOutput::Timeout(_) => break,
                    RtcOutput::Transmit(t) if n == 1 => {
                        core.handle_datagram(now, *addr, &t.contents)
                    }
                    RtcOutput::Transmit(t) => {
                        let data = t.contents.to_vec();
                        let rtp = data[0] & 0xC0 == 0x80 && !(72..=78).contains(&(data[1] & 0x7F));
                        let ssrc = u32::from_be_bytes(data[8..12].try_into().unwrap());
                        let layer = layers.iter().flatten().find(|l| l.0 == ssrc);
                        let (i, kind) = match layer {
                            _ if !rtp => (4, Kind::Other),
                            _ if voice == Some(ssrc) => {
                                (0, Kind::Voice(spoken.pop_front().unwrap()))
                            }
                            Some((_, layer)) => (1 + *layer as usize, Kind::Layer(*layer)),
                            None => (3, Kind::Resend),
                        };
                        out.sent[ms as usize / 1_000][i] += data.len() + HEADERS;
                        if !link.send(start, now, kind, data)
                            && let Kind::Voice(at) = kind
                        {
                            out.voice.push((at, None));
                        }
                    }
                    RtcOutput::Event(RtcEvent::MediaData(data))
                        if n == 1 && data.params.spec().codec == Codec::Vp8 =>
                    {
                        if !data.contiguous
                            && let Some(mut writer) = peer.rtc.writer(data.mid)
                        {
                            let _ = writer.request_keyframe(data.rid, KeyframeRequestKind::Pli);
                        }
                        let main = data.data.last() == Some(&(Layer::Main as u8));
                        let layer = if main { Layer::Main } else { Layer::Thumb };
                        out.seen.push((ms, layer));
                    }
                    RtcOutput::Event(RtcEvent::KeyframeRequest(asked)) if n == 0 => {
                        let layer = asked.rid.and_then(|rid| Layer::from_rid(&rid));
                        for coder in &mut coders {
                            coder.key |= layer.is_none_or(|l| l == coder.layer)
                        }
                    }
                    RtcOutput::Event(RtcEvent::EgressBitrateEstimate(BweKind::Twcc {
                        can_probe,
                        ..
                    })) if n == 0 => peer.uplink.ready(can_probe),
                    RtcOutput::Event(RtcEvent::PeerStats(stats)) if n == 0 => {
                        let loss = stats.egress_loss_fraction.unwrap_or(0.);
                        if stats.timestamp >= link_due {
                            link_due = stats.timestamp + LINK;
                            peer.measured(stats.rtt, loss);
                        }
                        if let Some(estimate) = stats.bwe_tx {
                            peer.uplink
                                .estimate(now, estimate.as_u64(), stats.rtt, loss)
                        }
                    }
                    _ => {}
                }
            }
        }
        for t in core.take_outgoing() {
            let n = usize::from(t.destination == peers[1].0);
            down.push_back((now + delay, n, t.contents.to_vec()));
        }
    }
    out
}

/// What a run came to between two seconds.
#[derive(Debug)]
struct Figures {
    /// Percent of the voice's packets, and how long beyond the link's own
    /// delay 95 of 100 took, in milliseconds.
    voice_lost: f64,
    voice_late: u64,
    /// Sent, in kbit/s: voice, main, thumb, resends and padding, the rest.
    kbps: [usize; 5],
    /// What the viewer got: pictures a second, how many of 100 were main,
    /// and the longest wait for one, in milliseconds.
    fps: usize,
    main: usize,
    gap: u64,
}
impl Run {
    fn figures(&self, from: u64, to: u64) -> Figures {
        let (start, end) = (from * 1_000, to * 1_000);
        let voice: Vec<_> = self
            .voice
            .iter()
            .filter(|v| (start..end).contains(&v.0))
            .collect();
        let mut late: Vec<u64> = voice
            .iter()
            .filter_map(|(at, got)| Some((*got)? - at - DELAY.as_millis() as u64))
            .collect();
        late.sort_unstable();
        let sent = &self.sent[from as usize..to as usize];
        let seen: Vec<_> = self
            .seen
            .iter()
            .filter(|s| (start..end).contains(&s.0))
            .collect();
        let mains = seen.iter().filter(|s| s.1 == Layer::Main).count();
        let mut last = start;
        let mut gap = 0;
        for at in seen.iter().map(|s| s.0).chain([end]) {
            gap = gap.max(at - last);
            last = at;
        }
        Figures {
            voice_lost: (voice.len() - late.len()) as f64 * 100. / voice.len().max(1) as f64,
            voice_late: late.get(late.len() * 95 / 100).copied().unwrap_or(0),
            kbps: std::array::from_fn(|i| {
                sent.iter().map(|s| s[i]).sum::<usize>() / 125 / sent.len()
            }),
            fps: seen.len() / (to - from) as usize,
            main: mains * 100 / seen.len().max(1),
            gap,
        }
    }
    /// Main's last limit by a second.
    fn main_at(&self, second: u64) -> Limit {
        let by = |l: &&(u64, Layer, Limit)| l.0 < second * 1_000 && l.1 == Layer::Main;
        self.limits
            .iter()
            .rfind(by)
            .map_or(Limit::default(), |l| l.2)
    }
}

#[test]
fn a_call_without_video_costs_what_its_voice_does() {
    let run = run(&[(0, 0, 0.)], 38, &[(4, 10), (22, 40)], true);
    for (from, to) in [(1, 4), (12, 22)] {
        let [_, main, thumb, resend, other] = run.figures(from, to).kbps;
        assert_eq!([main, thumb, resend], [0; 3]);
        assert!(other <= 5, "{other}");
    }
    // The camera's streams are others each time; the viewer follows them.
    let f = run.figures(32, 38);
    assert!(f.fps >= 20 && f.main > 95, "{f:?}");
}

#[test]
fn a_call_rests_beside_a_near_media_server() {
    let near = Duration::from_millis(1);
    let run = run_over(near, (0, false), &[(0, 0, 0.)], 14, &[], true);
    assert!(run.looks < 14 * 150, "{} looks", run.looks);
}

#[test]
fn a_good_uplink_carries_both_layers_at_their_presets() {
    let run = run(&[(0, 0, 0.)], 24, &[(2, 30)], true);
    assert_eq!(run.main_at(10), Limit::default());
    let f = run.figures(14, 24);
    assert!(f.kbps[1] > 1_200 && f.kbps[2] > 150, "{f:?}");
    assert!(f.voice_lost == 0. && f.voice_late < 20, "{f:?}");
    assert!(f.fps >= 20 && f.main > 95, "{f:?}");
}

#[test]
fn a_weak_uplink_keeps_the_voice_whole_and_a_small_picture() {
    for (rate, simulcast) in [(600_000, true), (250_000, false)] {
        let run = run(&[(0, rate, 0.)], 26, &[(2, 30)], simulcast);
        let f = run.figures(2, 26);
        assert!(f.voice_lost == 0. && f.voice_late < 200, "{f:?}");
        let f = run.figures(12, 26);
        assert!(f.fps >= 10 && f.voice_late < 100, "{f:?}");
        // Main is off beside the thumb; one layer alone never is.
        assert_eq!(run.main_at(12).paused, simulcast);
        assert_eq!(f.kbps[1] == 0, simulcast, "{f:?}");
    }
}

// Two readings two seconds apart say that the voice picked by hand is too
// heavy; some of it is lost until then, and nothing after.
#[test]
fn a_voice_too_heavy_for_its_uplink_comes_down() {
    let run = run_over(DELAY, (5, false), &[(0, 250_000, 0.)], 14, &[], true);
    let rates: Vec<_> = run.rates.iter().map(|r| r.1).collect();
    assert_eq!(rates, [256_000, 179_200]);
    assert!(run.rates[1].0 < 5_000, "{:?}", run.rates);
    let f = run.figures(0, 5);
    assert!(f.voice_lost < 10., "{f:?}");
    let f = run.figures(7, 14);
    assert!(f.voice_lost == 0. && f.voice_late < 100, "{f:?}");
}

#[test]
fn main_goes_when_the_uplink_drops_and_comes_back_with_it() {
    let steps = [(0, 3_000_000, 0.), (15, 500_000, 0.), (25, 3_000_000, 0.)];
    let run = run(&steps, 50, &[(2, 50)], true);
    assert_eq!(run.main_at(15), Limit::default());
    assert!(run.main_at(17).paused);
    // Main is whole about five seconds after the uplink is, later when the
    // first look at it finds nothing.
    assert_eq!(run.main_at(46), Limit::default());
    // And it stays so: what it sends then is no reason to hold it again.
    let back = |l: &&(u64, Layer, Limit)| l.0 > 25_000 && l.1 == Layer::Main;
    assert_eq!(run.limits.iter().filter(back).count(), 1);
    // What was on its way fills the link for a moment and takes some of
    // the voice with it; two seconds later nothing is left of that.
    let f = run.figures(15, 25);
    assert!(f.voice_lost < 10., "{f:?}");
    let f = run.figures(17, 25);
    assert!(f.voice_lost == 0. && f.voice_late < 200, "{f:?}");
    // The viewer goes on seeing pictures through every change of layer.
    let f = run.figures(18, 50);
    assert!(f.fps >= 8 && f.gap < 3_000, "{f:?}");
}

/// What a call does with uplinks of every kind, for whoever changes how it
/// shares them.
#[test]
#[ignore = "prints how each uplink is used"]
fn figures() {
    let turn = [(0, 3_000_000, 0.), (20, 500_000, 0.), (50, 3_000_000, 0.)];
    let runs: [(&str, &[Step], &[Span]); 7] = [
        ("unlimited", &[(0, 0, 0.)], &[(2, 12), (12, 60)]),
        ("1.5 Mbit/s", &[(0, 1_500_000, 0.)], &[(2, 12), (12, 60)]),
        ("600 kbit/s", &[(0, 600_000, 0.)], &[(2, 12), (12, 60)]),
        ("250 kbit/s", &[(0, 250_000, 0.)], &[(2, 12), (12, 60)]),
        ("5 % loss", &[(0, 0, 0.05)], &[(2, 12), (12, 60)]),
        (
            "5 % at 3 Mbit/s",
            &[(0, 3_000_000, 0.05)],
            &[(2, 12), (12, 60)],
        ),
        (
            "3 to 0.5 and back",
            &turn,
            &[(20, 25), (25, 50), (50, 60), (60, 100)],
        ),
    ];
    std::thread::scope(|scope| {
        for (name, steps, spans) in runs {
            for simulcast in [true, false] {
                scope.spawn(move || {
                    let run = run(steps, spans[spans.len() - 1].1, &[(2, 100)], simulcast);
                    for (from, to) in spans {
                        println!(
                            "{name}, simulcast {simulcast}, {from}-{to} s: {:?}",
                            run.figures(*from, *to)
                        );
                    }
                });
            }
        }
    });
}

/// What each choice of the voice's quality comes to, alone and beside a
/// camera, for whoever changes how it follows the link.
#[test]
#[ignore = "prints how the voice does on each uplink"]
fn voice_figures() {
    let uplinks: [(&str, &[Step]); 6] = [
        ("unlimited", &[(0, 0, 0.)]),
        ("1.5 Mbit/s", &[(0, 1_500_000, 0.)]),
        ("600 kbit/s", &[(0, 600_000, 0.)]),
        ("250 kbit/s", &[(0, 250_000, 0.)]),
        ("100 kbit/s", &[(0, 100_000, 0.)]),
        ("20 % loss from 15 s", &[(0, 0, 0.), (15, 0, 0.2)]),
    ];
    std::thread::scope(|scope| {
        for (name, steps) in uplinks {
            let voices = [
                (0, false, false),
                (0, false, true),
                (0, true, true),
                (4, false, true),
                (5, false, false),
                (5, false, true),
            ];
            for (quality, encrypted, camera) in voices {
                scope.spawn(move || {
                    let camera: &[Span] = if camera { &[(2, 100)] } else { &[] };
                    let voice = (quality, encrypted);
                    let run = run_over(DELAY, voice, steps, 48, camera, !encrypted);
                    let spans = [(0, 4), (4, 8), (12, 20), (24, 32), (36, 44)];
                    let of = |(from, to)| {
                        let f = run.figures(from, to);
                        let coded = &run.coded[from as usize..to as usize];
                        format!(
                            "{from}-{to} s: {} kb/s, {:.1} % lost, {} ms late, {} fps, sent {:?}",
                            coded.iter().sum::<usize>() / 125 / coded.len(),
                            f.voice_lost,
                            f.voice_late,
                            f.fps,
                            f.kbps
                        )
                    };
                    println!(
                        "{name}, quality {quality}, encrypted {encrypted}, camera {}: rates {:?}; {}",
                        !camera.is_empty(),
                        run.rates,
                        spans.map(of).join("; ")
                    );
                });
            }
        }
    });
}
