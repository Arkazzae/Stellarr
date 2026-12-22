//! What an encrypted call shows to whoever sees its packets go by: the media
//! server, or the network on the way. Nothing of when somebody speaks, as the
//! web's (docs/rtc-protocol.md).
use super::*;
use stellarr_media::core::{Core, CoreConfig};

/// A packet of sound from outside: the millisecond it went, its size, its
/// marker bit, and its media time since the first.
type Seen = (u64, usize, bool, u32);
/// What the microphone gives in 20 ms, nothing while it is opening or gone,
/// and the talk key in push to talk.
type Heard = (Option<[f32; audio::N]>, Option<bool>);

/// What goes by of one member's sound while their microphone hears `heard`,
/// a second into the call. The loss it plans for is `loss`.
fn seen(encrypted: bool, heard: &[Heard], loss: f32) -> Vec<Seen> {
    let server: SocketAddr = "192.0.2.1:49000".parse().unwrap();
    let mut core = Core::new(
        CoreConfig {
            candidates: vec![server],
            receive_label: None,
        },
        "test".into(),
    );
    let user = |n: u32| format!("00000000-0000-4000-8000-{n:012x}");
    let start = Instant::now();
    let mut peers = Vec::new();
    for n in 2..4 {
        let client: SocketAddr = format!("192.0.2.{n}:45000").parse().unwrap();
        let session = core.create_session(start, &user(1), &user(n)).unwrap();
        let (mut peer, offer) = Peer::new(client, start, false).unwrap();
        peer.mixer = audio::talking(heard[0].1.is_some());
        if encrypted {
            peer.encrypt(sframe::fixture(&user(n), &user(5 - n)))
                .unwrap();
        }
        let sdp = offer["sdp"].as_str().unwrap();
        core.offer(start, &session.session_id, sdp).unwrap();
        peers.push((client, session.session_id, peer));
    }
    let (mut seq, mut out) = (0, Vec::<Seen>::new());
    let begin = 1_000;
    for ms in 0..begin + heard.len() as u64 * 20 {
        let now = start + Duration::from_millis(ms);
        for e in core.events(Some("test"), seq).events {
            seq = e.seq;
            let v = serde_json::to_value(&*e).unwrap();
            let (_, id, peer) = peers.iter_mut().find(|p| p.1 == v["sessionId"]).unwrap();
            let kind = v["kind"].as_str().unwrap();
            let answers = peer.signal(&Directory::default(), kind, v["payload"].clone());
            for (_, data) in answers.unwrap().iter().filter(|a| a.0 == "answer") {
                let (sdp, n) = (&data["sdp"], &data["negotiationId"]);
                let (sdp, n) = (sdp.as_str().unwrap(), n.as_u64().unwrap());
                core.answer(now, id, sdp, n).unwrap();
            }
        }
        if core.poll_timeout().is_some_and(|t| t <= now) {
            core.handle_timeout(now);
        }
        let sender = &mut peers[0].2;
        if ms >= begin && ms % 20 == 0 {
            assert!(sender.rtc.is_connected());
            // The call's tick.
            let (pcm, held) = &heard[(ms - begin) as usize / 20];
            sender.mixer.link_loss(loss);
            match pcm {
                Some(pcm) => {
                    for spoken in sender.mixer.hear(pcm, *held, now) {
                        sender.speak(spoken).unwrap();
                    }
                }
                None => sender.mixer.unfed(),
            }
            sender.keep(now).unwrap();
        }
        let mic = sender.mic;
        let mut direct = sender.rtc.direct_api();
        let voice = direct.stream_tx_by_mid(mic, None).map(|s| *s.ssrc());
        for (n, (addr, _, peer)) in peers.iter_mut().enumerate() {
            loop {
                match peer.rtc.poll_output().unwrap() {
                    RtcOutput::Timeout(t) if peer.due(t) <= now => peer.look(now).unwrap(),
                    RtcOutput::Timeout(_) => break,
                    RtcOutput::Transmit(t) => {
                        let data = &t.contents;
                        let word = |i: usize| {
                            data.get(i..i + 4)
                                .map(|b| u32::from_be_bytes(b.try_into().unwrap()))
                        };
                        let rtp = data[0] & 0xC0 == 0x80;
                        if n == 0 && rtp && voice.is_some() && word(8) == voice {
                            let time = word(4).unwrap();
                            out.push((ms, data.len(), data[1] & 0x80 != 0, time));
                        }
                        core.handle_datagram(now, *addr, data)
                    }
                    _ => {}
                }
            }
        }
        for t in core.take_outgoing() {
            let (addr, _, peer) = peers.iter_mut().find(|p| p.0 == t.destination).unwrap();
            let r = Receive::new(Protocol::Udp, server, *addr, &t.contents).unwrap();
            peer.rtc.handle_input(Input::Receive(now, r)).unwrap();
        }
    }
    let first = out[0].3;
    out.iter()
        .map(|s| (s.0, s.1, s.2, s.3.wrapping_sub(first)))
        .collect()
}

#[test]
fn an_encrypted_voice_looks_the_same_whoever_speaks() {
    const FRAMES: usize = 140;
    // A quiet room, a voice from 0.6 s to 2 s, and a room again.
    let mut said = audio::room_then_voice(100, 30);
    said.extend(audio::room_then_voice(40, 40));
    let hears = |key: &dyn Fn(usize) -> Option<bool>| -> Vec<Heard> {
        let frames = said.as_chunks::<{ audio::N }>().0;
        (0..FRAMES).map(|i| (Some(frames[i]), key(i))).collect()
    };
    let voice = hears(&|_| None);
    let silence = vec![(Some([0.; audio::N]), None); FRAMES];

    // One packet every 20 ms, 960 samples further each time. The counter in
    // a sealed frame takes another byte from the eighth on.
    let still = seen(true, &silence, 0.);
    assert_eq!(still.len(), FRAMES, "{still:?}");
    for (i, (ms, size, marker, time)) in still.iter().enumerate() {
        assert_eq!((*ms, *time), (1_000 + i as u64 * 20, i as u32 * 960));
        assert!(!marker && (i < 8 || *size == still[8].1), "{i}: {size}");
    }
    assert_eq!(seen(true, &voice, 0.), still);
    // Nor does the loss the encoder plans for show.
    assert_eq!(seen(true, &voice, 0.2), still);

    // Push to talk: the key up, down, and pressed for a while.
    let keys: [fn(usize) -> bool; 3] = [|_| false, |_| true, |i| (50..80).contains(&i)];
    for key in keys {
        assert_eq!(seen(true, &hears(&|i| Some(key(i))), 0.), still);
    }
    // The microphone is still opening for half a second, and goes away near
    // the end.
    let mut late = voice.clone();
    for (i, frame) in late.iter_mut().enumerate() {
        if !(25..110).contains(&i) {
            frame.0 = None;
        }
    }
    assert_eq!(seen(true, &late, 0.), still);

    // This would have seen it: without encryption the voice stands out.
    let plain = seen(false, &silence, 0.);
    let heard = seen(false, &voice, 0.);
    assert!(plain.len() < FRAMES / 10 && heard.len() > 60);
}
