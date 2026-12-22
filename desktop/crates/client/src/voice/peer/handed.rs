//! What a viewer gets of people who come one after another, each with a
//! voice, a camera and a screen, over a link that loses packets: real
//! [`Peer`]s and the media server's core, in simulated time. Everybody after
//! the first is heard and shown in the sections of somebody who left.
use super::*;
use std::collections::{HashSet, VecDeque};
use stellarr_media::core::{Core, CoreConfig};
use video::Layer;

const ROOM: &str = "00000000-0000-4000-8000-000000000001";
const PEOPLE: u8 = 8;
/// How long each one stays, and how long nobody is there after.
const STAY: u64 = 5_000;
const BREAK: u64 = 500;
/// How far apart a layer's pictures are. Two layers of both then fit an uplink
/// nothing has measured yet.
const PICTURES: u64 = 200;
/// How far apart the packets of a voice are.
const VOICE: u64 = 20;
/// How long a packet takes to the viewer, and of how many one is lost on the
/// way: of the pictures', and of the voices'.
const DELAY: u64 = 20;
const LOSS: usize = 25;

fn user(n: u8) -> String {
    format!("00000000-0000-4000-8000-{n:012x}")
}

/// A VP8 key frame's start, then what tells this picture from the others. It
/// takes two packets.
fn picture(by: u8, source: Source, layer: Layer, number: u8) -> Vec<u8> {
    let mut data = vec![0x10, 0x02, 0x00, 0x9d, 0x01, 0x2a, 0x40, 0x01, 0xb4, 0x00];
    data.extend([by, source as u8, layer as u8]);
    data.resize(2_000, number);
    data
}

/// A packet of a voice, as Opus begins one, then whose it is and which.
fn voice(by: u8, number: u64) -> Vec<u8> {
    let mut data = vec![0xfc, by];
    data.extend((number as u16).to_be_bytes());
    data.resize(60, 0);
    data
}

struct Member {
    addr: SocketAddr,
    session: String,
    peer: Peer,
}
impl Member {
    fn join(core: &mut Core, n: u8, now: Instant, simulcast: bool) -> Self {
        let addr = format!("192.0.2.{}:45000", n + 2).parse().unwrap();
        let (peer, offer) = Peer::new(addr, now, simulcast).unwrap();
        let session = core.create_session(now, ROOM, &user(n)).unwrap().session_id;
        let sdp = offer["sdp"].as_str().unwrap();
        core.offer(now, &session, sdp).unwrap();
        Self {
            addr,
            session,
            peer,
        }
    }
}

fn everybody_is_heard_and_shown(simulcast: bool) {
    let server: SocketAddr = "192.0.2.1:49000".parse().unwrap();
    let mut core = Core::new(
        CoreConfig {
            candidates: vec![server],
            receive_label: None,
        },
        "test".into(),
    );
    let start = Instant::now();
    let mut directory = Directory::default();
    let seats: Vec<_> = (0..=PEOPLE)
        .map(|n| json!({"userId":user(n),"displayName":"Test","muted":false}))
        .collect();
    directory.receive(&json!({"name":"VoiceParticipantChanged","data":{"channelId":"room","sequence":1,"participants":seats}})).unwrap();
    for n in 1..=PEOPLE {
        directory.receive(&json!({"name":"VoiceSignal","data":{"fromUserId":user(n),"kind":"state","protocolVersion":1,"payload":json!({"cameraStreamId":"camera","screenStreamId":"screen"}).to_string()}})).unwrap();
    }
    let layers: &[Layer] = if simulcast {
        &[Layer::Thumb, Layer::Main]
    } else {
        &[Layer::Main]
    };
    let mut viewer = Member::join(&mut core, 0, start, simulcast);
    let watcher = viewer.addr;
    let mut shown: Option<Member> = None;
    let mut down: VecDeque<(u64, Vec<u8>)> = VecDeque::new();
    let (mut seq, mut carried, mut spoken) = (0, 0, 0);
    // The size of the first and of the latest packet of each voice.
    let mut sizes = HashMap::new();
    let mut sections = [HashSet::new(), HashSet::new()];
    let mut got = HashSet::new();
    for ms in 0..u64::from(PEOPLE) * (STAY + BREAK) {
        let now = start + Duration::from_millis(ms);
        let (by, at) = ((ms / (STAY + BREAK)) as u8 + 1, ms % (STAY + BREAK));
        if at == 0 {
            shown = Some(Member::join(&mut core, by, now, simulcast));
            // Large and small by turns, which is another layer where there
            // are two.
            viewer.peer.large = by % 2 == 0;
        } else if at == STAY {
            core.delete_session(now, &shown.take().unwrap().session)
        }
        for event in core.events(Some("test"), seq).events {
            seq = event.seq;
            let v = serde_json::to_value(&*event).unwrap();
            let mut members = std::iter::once(&mut viewer).chain(&mut shown);
            let Some(member) = members.find(|m| m.session == v["sessionId"]) else {
                continue;
            };
            let (id, peer) = (&member.session, &mut member.peer);
            let kind = v["kind"].as_str().unwrap();
            for (kind, data) in peer.signal(&directory, kind, v["payload"].clone()).unwrap() {
                if kind == "answer" {
                    let number = data["negotiationId"].as_u64().unwrap();
                    let sdp = data["sdp"].as_str().unwrap();
                    core.answer(now, id, sdp, number).unwrap();
                    if member.addr == watcher {
                        // The viewer's own camera goes on or off at once. That
                        // answer comes before the first picture, and names its
                        // stream as well.
                        let own = peer.rtc.media(peer.camera).unwrap().direction();
                        let mut changes = peer.rtc.sdp_api();
                        let turned = if own == Direction::Inactive {
                            Direction::SendOnly
                        } else {
                            Direction::Inactive
                        };
                        changes.set_direction(peer.camera, turned);
                        let (offer, pending) = changes.apply().unwrap();
                        peer.pending = Some(pending);
                        core.offer(now, id, &offer.to_sdp_string()).unwrap();
                    }
                    continue;
                }
                peer.wanted.clone_from(&peer.sources);
                let wants = peer.subscriptions();
                let list = |key: &str| {
                    serde_json::from_value::<Vec<String>>(wants[key].clone()).unwrap_or_default()
                };
                let (mids, small) = (list("mids"), list("thumbnailMids"));
                core.set_camera_subscriptions(now, id, &mids, &small)
                    .unwrap()
            }
        }
        while down.front().is_some_and(|d| d.0 <= ms) {
            let (_, data) = down.pop_front().unwrap();
            let r = Receive::new(Protocol::Udp, server, viewer.addr, &data).unwrap();
            let input = Input::Receive(now, r);
            viewer.peer.rtc.handle_input(input).unwrap();
        }
        if core.poll_timeout().is_some_and(|t| t <= now) {
            core.handle_timeout(now);
        }
        if at % VOICE == 0
            && let Some(Member { peer, .. }) = &mut shown
            && peer.rtc.is_connected()
        {
            peer.send(at, now, voice(by, at / VOICE), false).unwrap();
        }
        if at % PICTURES == 0
            && let Some(Member { peer, .. }) = &mut shown
            && peer.rtc.is_connected()
        {
            for source in [Source::Camera, Source::Screen] {
                for layer in layers {
                    let picture = video::Encoded {
                        layer: *layer,
                        codec: Codec::Vp8,
                        data: picture(by, source, *layer, (at / PICTURES) as u8),
                        keyframe: true,
                        at_us: ms * 1_000,
                        simulcast,
                    };
                    peer.video(source, picture, now).unwrap();
                }
            }
        }
        for member in std::iter::once(&mut viewer).chain(&mut shown) {
            let peer = &mut member.peer;
            loop {
                match peer.rtc.poll_output().unwrap() {
                    RtcOutput::Timeout(t) if peer.due(t) <= now => peer.look(now).unwrap(),
                    RtcOutput::Timeout(_) => break,
                    RtcOutput::Transmit(t) => core.handle_datagram(now, member.addr, &t.contents),
                    RtcOutput::Event(RtcEvent::MediaData(data)) => {
                        let sound = data.params.spec().codec == Codec::Opus;
                        sections[usize::from(sound)].insert(data.mid);
                        got.insert(data.data.to_vec());
                    }
                    _ => {}
                }
            }
        }
        for t in core.take_outgoing() {
            let data = t.contents.to_vec();
            if t.destination == viewer.addr {
                let rtp = data[0] & 0xC0 == 0x80;
                // Opus, and what is longer than padding ever is.
                let (speaks, shows) = (data[1] & 0x7F == 111, data.len() > 500);
                let count = if rtp && speaks {
                    let sizes = sizes.entry(by).or_insert([data.len(); 2]);
                    sizes[1] = data.len();
                    &mut spoken
                } else if rtp && shows {
                    &mut carried
                } else {
                    down.push_back((ms + DELAY, data));
                    continue;
                };
                *count += 1;
                if *count % LOSS != 0 {
                    down.push_back((ms + DELAY, data))
                }
            } else if let Some(member) = shown.as_mut().filter(|m| m.addr == t.destination) {
                let r = Receive::new(Protocol::Udp, server, member.addr, &data).unwrap();
                let input = Input::Receive(now, r);
                member.peer.rtc.handle_input(input).unwrap();
            }
        }
    }
    assert!(carried / LOSS > 20 && spoken / LOSS > 60);
    // A section for each camera and each screen, and one for each voice or
    // the sound of its screen, which nobody sends.
    let [pictures, sounds] = sections.map(|of| of.len());
    assert!(pictures == 2 && sounds <= 2, "{pictures} and {sounds}");
    let mut missing = Vec::new();
    for by in 1..=PEOPLE {
        // The media server stops naming a voice's section once it is told that
        // the voice arrives: with its first packet where somebody's was before,
        // and in a new section not within one stay.
        let [first, last] = sizes[&by];
        assert_eq!(first > last, by > 1, "{first} and {last} bytes of {by}");
        // Loss is all that a voice misses, from a second after they came.
        for second in 1..STAY / 1_000 {
            let packets = second * 1_000 / VOICE..(second + 1) * 1_000 / VOICE - DELAY / VOICE;
            let lost = packets.filter(|n| !got.contains(&voice(by, *n))).count();
            assert!(lost <= 50 / LOSS + 1, "{lost} of {by} in second {second}");
        }
        for source in [Source::Camera, Source::Screen] {
            // A moment to connect in, and one the last resends need.
            for number in 6..(STAY / PICTURES) as u8 - 2 {
                let mut sizes = layers.iter().map(|l| picture(by, source, *l, number));
                if !sizes.any(|p| got.contains(&p)) {
                    missing.push((by, source as u8, number))
                }
            }
        }
    }
    assert!(missing.is_empty(), "{missing:?}");
}

#[test]
fn a_section_that_changes_hands_carries_the_next_voice_and_picture() {
    everybody_is_heard_and_shown(false);
}

#[test]
fn a_section_that_changes_hands_carries_the_next_layers() {
    everybody_is_heard_and_shown(true);
}
