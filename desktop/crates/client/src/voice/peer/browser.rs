//! An opt-in real Chromium peer against the same Rust SFU and decoder as calls.
//! SDP travels over pipes, datagrams only on 127.0.0.1. No login or devices.
use super::*;
use std::{
    collections::HashSet,
    io::{BufRead, BufReader, Write},
    net::UdpSocket,
    process::{Command, Stdio},
    thread,
};
use stellarr_media::core::{Core, CoreConfig};

#[test]
#[ignore = "requires local Playwright Chromium and FFmpeg"]
fn chromium_stage() {
    let mut child = Command::new("node")
        .arg("../../tools/browser-stage.mjs")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut pipe = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if tx
                .send(serde_json::from_str::<Value>(&line).unwrap())
                .is_err()
            {
                break;
            }
        }
    });
    let offer = rx.recv_timeout(Duration::from_secs(12)).unwrap();
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    socket.set_nonblocking(true).unwrap();
    let server = socket.local_addr().unwrap();
    let local = "192.0.2.2:45000".parse().unwrap();
    let mut core = Core::new(
        CoreConfig {
            candidates: vec![server],
            receive_label: None,
        },
        "stage".into(),
    );
    let start = Instant::now();
    let room = "00000000-0000-4000-8000-000000000001";
    let viewer = "00000000-0000-4000-8000-000000000002";
    let sender = "00000000-0000-4000-8000-000000000003";
    let native = core.create_session(start, room, viewer).unwrap().session_id;
    let web = core.create_session(start, room, sender).unwrap().session_id;
    let (mut peer, local_offer) = Peer::new(local, start, false).unwrap();
    let mut directory = Directory::default();
    directory.receive(&json!({"name":"VoiceParticipantChanged","data":{"channelId":room,"sequence":1,"participants":[{"userId":sender,"displayName":"Chromium","muted":true}]}})).unwrap();
    directory.receive(&json!({"name":"VoiceSignal","data":{"fromUserId":sender,"kind":"state","protocolVersion":1,"payload":offer["tracks"].to_string()}})).unwrap();
    core.offer(start, &native, local_offer["sdp"].as_str().unwrap())
        .unwrap();
    core.offer(start, &web, offer["sdp"].as_str().unwrap())
        .unwrap();
    let mut seq = 0;
    let mut decoders = Vec::<Remote>::new();
    // As calls without encryption send them: cameras in VP8, screens in VP9.
    let camera = video::keyframe(Codec::Vp8);
    let screen = video::keyframe(Codec::Vp9);
    let mut sent = 0;
    let mut chromium = HashSet::new();
    let mut decoded = [false; 2];
    let mut buf = [0; 4096];
    let mut paused = None;
    let mut resumed = false;
    let mut stopping = None;
    let mut camera_continued = false;
    while start.elapsed() < Duration::from_secs(20) {
        let now = Instant::now();
        let ms = start.elapsed().as_millis() as u64;
        for v in rx.try_iter() {
            match v["kind"].as_str().unwrap() {
                "subscriptions" => core
                    .set_subscriptions(
                        now,
                        &web,
                        &serde_json::from_value::<Vec<String>>(v["mids"].clone()).unwrap(),
                    )
                    .unwrap(),
                "answer" => core
                    .answer(
                        now,
                        &web,
                        v["sdp"].as_str().unwrap(),
                        v["negotiationId"].as_u64().unwrap(),
                    )
                    .unwrap(),
                "render" => {
                    chromium.insert(v["mid"].as_str().unwrap().to_string());
                }
                _ => panic!(),
            }
        }
        for e in core.events(Some("stage"), seq).events {
            seq = e.seq;
            let v = serde_json::to_value(&*e).unwrap();
            if v["sessionId"] == web {
                writeln!(pipe, "{v}").unwrap();
                continue;
            }
            for (kind, data) in peer
                .signal(
                    &directory,
                    v["kind"].as_str().unwrap(),
                    v["payload"].clone(),
                )
                .unwrap()
            {
                match kind {
                    "subscriptions" => {
                        peer.wanted = peer.sources.clone();
                        peer.watching = peer
                            .sources
                            .iter()
                            .find(|t| t.source == Source::Screen)
                            .cloned();
                        let data = peer.subscriptions();
                        core.set_subscriptions(
                            now,
                            &native,
                            &serde_json::from_value::<Vec<String>>(data["mids"].clone()).unwrap(),
                        )
                        .unwrap();
                    }
                    "answer" => core
                        .answer(
                            now,
                            &native,
                            data["sdp"].as_str().unwrap(),
                            data["negotiationId"].as_u64().unwrap(),
                        )
                        .unwrap(),
                    _ => panic!(),
                }
            }
        }
        if core.poll_timeout().is_some_and(|t| t <= now) {
            core.handle_timeout(now);
        }
        while let Ok((n, addr)) = socket.recv_from(&mut buf) {
            assert!(addr.ip().is_loopback());
            core.handle_datagram(now, addr, &buf[..n]);
        }
        if let Some(offer) = peer.offer([Some(1), Some(1), None]) {
            core.offer(now, &native, offer["sdp"].as_str().unwrap())
                .unwrap();
        }
        if peer.rtc.is_connected() && ms > sent + 100 {
            let packet = video::Encoded::main(Codec::Vp8, camera.clone(), ms);
            peer.video(Source::Camera, packet, now).unwrap();
            let packet = video::Encoded::main(Codec::Vp9, screen.clone(), ms);
            peer.video(Source::Screen, packet, now).unwrap();
            sent = ms;
        }
        loop {
            match peer.rtc.poll_output().unwrap() {
                RtcOutput::Timeout(t) if peer.due(t) <= now => peer.look(now).unwrap(),
                RtcOutput::Timeout(_) => break,
                RtcOutput::Transmit(t) => core.handle_datagram(now, local, &t.contents),
                RtcOutput::Event(RtcEvent::MediaData(data)) => {
                    assert!(
                        !paused.is_some_and(|p| ms > p + 250),
                        "media after unsubscribe"
                    );
                    if let Some(t) = peer.wanted.iter().find(|t| t.mid == *data.mid) {
                        if stopping.is_some_and(|p| ms > p + 350) {
                            assert_eq!(t.source, Source::Camera);
                            camera_continued = true;
                        }
                        if !decoders.iter().any(|d| d.track == *t) {
                            decoders.push(Remote::new(t.clone(), &Default::default()))
                        }
                        let remote = decoders.iter_mut().find(|d| d.track == *t).unwrap();
                        // As the call does: a track that starts between key
                        // frames asks for one.
                        if remote.push(data.params.spec().codec, &data.data, data.time.as_micros())
                            && let Some(mut writer) = peer.rtc.writer(data.mid)
                        {
                            let _ = writer.request_keyframe(data.rid, KeyframeRequestKind::Pli);
                        }
                    }
                }
                _ => {}
            }
        }
        for t in core.take_outgoing() {
            if t.destination == local {
                let r = Receive::new(Protocol::Udp, server, local, &t.contents).unwrap();
                peer.rtc.handle_input(Input::Receive(now, r)).unwrap();
            } else {
                assert!(t.destination.ip().is_loopback());
                socket.send_to(&t.contents, t.destination).unwrap();
            }
        }
        for d in &mut decoders {
            if let Some(picture) = d.picture() {
                // The camera is red and the screen green, in the middle of
                // a picture at the stream's own size.
                let [y, _, v] = picture.planes();
                let (w, h) = (picture.width() as usize, picture.height() as usize);
                let (luma, chroma) = (y[h / 2 * w + w / 2], v[h / 4 * w.div_ceil(2) + w / 4]);
                let screen = d.track.source == Source::Screen;
                if screen {
                    assert!(luma > 120 && chroma < 80, "{luma} {chroma}");
                } else {
                    assert!(chroma > 180, "{chroma}");
                }
                decoded[usize::from(screen)] = true;
            }
        }
        if stopping.is_some_and(|p| ms > p + 800) && camera_continued {
            break;
        }
        if decoded == [true, true] && chromium.len() == 2 && resumed && stopping.is_none() {
            writeln!(pipe, "{}", json!({"kind":"stopScreen"})).unwrap();
            stopping = Some(ms);
        }
        if decoded == [true, true] && chromium.len() == 2 && !resumed {
            peer.wanted.clear();
            decoders.clear();
            core.set_subscriptions(now, &native, &[]).unwrap();
            decoded = [false; 2];
            paused = Some(ms);
        }
        if paused.is_some_and(|p| ms > p + 450) {
            peer.wanted = peer.sources.clone();
            core.set_subscriptions(
                now,
                &native,
                &peer
                    .wanted
                    .iter()
                    .map(|t| t.mid.clone())
                    .collect::<Vec<_>>(),
            )
            .unwrap();
            paused = None;
            resumed = true;
        }
        thread::sleep(Duration::from_millis(2));
    }
    drop(pipe);
    assert!(child.wait().unwrap().success());
    println!(
        "browser videos {chromium:?}, decoded {decoded:?}, resumed {resumed}, elapsed {:?}",
        start.elapsed()
    );
    assert!(camera_continued && resumed && decoded == [true, true] && chromium.len() == 2);
}
