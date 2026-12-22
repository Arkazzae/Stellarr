use super::super::turn::{self, Relay, config::Mode};
use super::*;
use stellarr_media::{config::Config, server};
use tokio::net::TcpListener;

const SECRET: &str = "disposable-media-control";
const ROOM: &str = "00000000-0000-4000-8000-000000000001";
const IDS: [&str; 2] = [
    "00000000-0000-4000-8000-000000000002",
    "00000000-0000-4000-8000-000000000003",
];

fn answer(addr: SocketAddr) -> String {
    format!(
        "a=candidate:1 1 udp 2113929471 {} {} typ host\r\na=candidate:2 1 tcp 1518280447 {} {} typ host tcptype passive\r\n",
        addr.ip(),
        addr.port(),
        addr.ip(),
        addr.port()
    )
}
#[test]
fn restrict_destinations() {
    let endpoints = |sdp: &str, hub| hosts(sdp, hub).1;
    let hub = "127.0.0.1".parse().unwrap();
    let mut list = String::new();
    for a in [
        "0.0.0.0:1234",
        "169.254.169.254:8000",
        "10.0.0.1:8000",
        "127.0.0.1:22",
        "224.2.3.4:49000",
        "127.0.0.1:5000",
        "127.0.0.1:5001",
        "127.0.0.1:5002",
    ] {
        list += &answer(a.parse().unwrap())
    }
    assert_eq!(
        endpoints(&list, hub),
        [SocketAddr::new(hub, 5000), SocketAddr::new(hub, 5001)]
    );
    assert!(endpoints(&list, "192.0.2.2".parse().unwrap()).is_empty());
    assert!(endpoints(&list.replace("passive", "active"), hub).is_empty());
    assert!(endpoints(&list.replace("udp", "tcp"), hub).is_empty());
}
#[tokio::test]
async fn split_frames_and_shutdown() {
    let mut data = &[0, 0, 0, 2, 1, 2, 8, 1][..];
    assert_eq!(read_frame(&mut data).await.unwrap(), vec![1, 2]);
    assert!(read_frame(&mut data).await.is_err());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let mut tcp = Fallback::new(addr.ip(), addr.ip());
    let send = || Transmit {
        proto: Protocol::Tcp,
        source: label(addr.ip()),
        destination: addr,
        contents: vec![1, 2].into(),
    };
    tcp.send(send(), false);
    assert!(tcp.tasks.is_empty());
    assert_eq!(tcp.authorize(&answer(addr)), [addr]);
    // Only the first answer opens a way out; a later one adds none.
    let later = SocketAddr::new(addr.ip(), addr.port() ^ 1);
    assert!(tcp.authorize(&answer(later)).is_empty());
    assert_eq!(tcp.paths, [addr]);
    tcp.send(send(), false);
    assert!(tcp.tasks.is_empty());
    tcp.after = Some(Instant::now());
    tcp.send(send(), true);
    assert!(tcp.tasks.is_empty());
    tcp.send(send(), false);
    timeout(Duration::from_secs(2), async {
        let (mut client, _) = listener.accept().await.unwrap();
        let mut frame = [0; 4];
        client.read_exact(&mut frame).await.unwrap();
        assert_eq!(frame, [0, 2, 1, 2]);
        client.write_all(&[0]).await.unwrap();
        tokio::task::yield_now().await;
        client.write_all(&[2, 5, 6, 0, 1, 7, 0]).await.unwrap();
        assert_eq!(tcp.receive().await, (addr, vec![5, 6]));
        assert_eq!(tcp.receive().await, (addr, vec![7]));
        drop(tcp);
        assert_eq!(client.read(&mut frame).await.unwrap(), 0);
    })
    .await
    .unwrap()
}

struct Side {
    id: String,
    peer: Peer,
    directory: Directory,
    udp: UdpSocket,
    tcp: Fallback,
    relay: Relay,
    received: [bool; 2],
}

async fn exchange(udp: bool, frame: Option<Vec<u8>>, mode: Option<Mode>) {
    let mut servers = vec![];
    let config = Config::from_lookup(|k| match k {
        "STELLARR_MEDIA_BIND" | "STELLARR_MEDIA_CONTROL_BIND" => Some("127.0.0.1:0".into()),
        "STELLARR_MEDIA_CONTROL_SECRET" => Some(SECRET.into()),
        _ => None,
    })
    .unwrap();
    let server = server::start(config).await.unwrap();
    let base = format!("http://{}/v1", server.control_addr());
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();
    let post = |path: &str, body: Value| {
        client
            .post(format!("{base}/sessions{path}"))
            .bearer_auth(SECRET)
            .json(&body)
            .send()
    };
    let mut sides = vec![];
    let begin = Instant::now();
    for (i, user) in IDS.iter().enumerate() {
        let other = IDS[1 - i];
        let created: Value = post("", json!({"roomId":ROOM,"userId":user}))
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json()
            .await
            .unwrap();
        let id = created["sessionId"].as_str().unwrap().to_owned();
        let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let addr = socket.local_addr().unwrap();
        // With UDP blocked, one side cannot even bind. The other drops
        // outbound UDP checks and must fall back while ICE is running.
        let local = if !udp && i == 0 {
            SocketAddr::new(addr.ip(), 0)
        } else {
            addr
        };
        let (mut peer, offer) = Peer::new(local, Instant::now(), false).unwrap();
        peer.mixer = audio::Mixer::ungated();
        assert!(offer["sdp"].as_str().unwrap().contains("tcptype active"));
        peer.crypto = Some(sframe::fixture(user, other));
        let mut directory = Directory::new(other.to_owned(), true);
        directory.local_id = Some(user.to_string());
        directory.receive(&json!({"name":"VoiceParticipantChanged","data":{"channelId":ROOM,"sequence":1,"participants":IDS.map(|id|json!({"displayName":"Test","userId":id,"muted":false}))}})).unwrap();
        directory.receive(&json!({"name":"VoiceSignal","data":{"fromUserId":other,"protocolVersion":1,"kind":"state","payload":json!({"cameraStreamId":"camera-1","encrypted":true}).to_string()}})).unwrap();
        assert!(directory.ready());
        post(&format!("/{id}/offer"), offer)
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
        sides.push(Side {
            id,
            peer,
            directory,
            udp: socket,
            relay: Relay::new(),
            tcp: Fallback::new(addr.ip(), addr.ip()),
            received: [false; 2],
        })
    }
    let mut seq = 0;
    let mut last_send = 0;
    let mut last_poll = None;
    let mut buf = [0; 4096];
    while begin.elapsed() < Duration::from_secs(10) {
        let ms = begin.elapsed().as_millis() as u64;
        if last_poll.is_none_or(|t| ms > t + 30) {
            last_poll = Some(ms);
            let result: Value = client
                .get(format!(
                    "{base}/events?epoch={}&after={seq}",
                    server.epoch()
                ))
                .bearer_auth(SECRET)
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap()
                .json()
                .await
                .unwrap();
            for e in result["events"].as_array().unwrap() {
                seq = e["seq"].as_u64().unwrap();
                let side = sides.iter_mut().find(|s| s.id == e["sessionId"]).unwrap();
                let payload = &e["payload"];
                let kind = e["kind"].as_str().unwrap();
                let replies = side
                    .peer
                    .signal(&side.directory, kind, payload.clone())
                    .unwrap();
                if kind == "answer" {
                    // The camera is offered once the first answer is in, so
                    // with one a second answer follows.
                    let first = side.tcp.after.is_none();
                    let hosts = side.tcp.authorize(payload["sdp"].as_str().unwrap());
                    assert_eq!(hosts.contains(&server.media_addr()), first);
                    assert!(first || hosts.is_empty(), "{hosts:?}");
                    assert_eq!(side.tcp.paths, [server.media_addr()]);
                    if let Some(mode) = mode.filter(|_| first) {
                        let (route, task) = turn::fixture::launch(server.media_addr(), mode).await;
                        servers.push(task);
                        side.relay
                            .start(route.peer.ip(), async move { Some(route) });
                    }
                }
                for (method, mut body) in replies {
                    if method == "subscriptions" {
                        side.peer.wanted.clone_from(&side.peer.sources);
                        body = side.peer.subscriptions();
                    }
                    post(&format!("/{}/{method}", side.id), body)
                        .await
                        .unwrap()
                        .error_for_status()
                        .unwrap();
                }
            }
        }
        for (i, s) in sides.iter_mut().enumerate() {
            let other = IDS[1 - i];
            let peer = &mut s.peer;
            let camera = frame.as_ref().map(|_| 1);
            if let Some(offer) = peer.offer([camera, None, None]) {
                let answer = post(&format!("/{}/offer", s.id), offer).await.unwrap();
                answer.error_for_status().unwrap();
            }
            if peer.rtc.is_connected() && ms >= last_send + 20 {
                let opus = peer
                    .mixer
                    .encode_frame(&mut [0.; audio::N], None, Instant::now())
                    .unwrap();
                peer.send(ms, Instant::now(), opus, false).unwrap();
                if let Some(frame) = &frame {
                    let packet = video::Encoded::main(Codec::Vp8, frame.clone(), ms);
                    peer.video(Source::Camera, packet, Instant::now()).unwrap();
                }
            }
            if udp {
                while let Ok((n, source)) = s.udp.try_recv_from(&mut buf) {
                    let r = Receive::new(
                        Protocol::Udp,
                        source,
                        s.udp.local_addr().unwrap(),
                        &buf[..n],
                    )
                    .unwrap();
                    peer.rtc
                        .handle_input(Input::Receive(Instant::now(), r))
                        .unwrap();
                }
            }
            s.relay.drain(&mut peer.rtc);
            while let Ok(packet) = s.tcp.rx.try_recv() {
                s.tcp.input(&mut peer.rtc, packet).unwrap()
            }
            loop {
                match peer.rtc.poll_output().unwrap() {
                    RtcOutput::Timeout(t) if t <= Instant::now() => peer
                        .rtc
                        .handle_input(Input::Timeout(Instant::now()))
                        .unwrap(),
                    RtcOutput::Timeout(_) => break,
                    RtcOutput::Transmit(t) => {
                        assert!(t.destination.ip().is_loopback());
                        if mode.is_some() {
                            if t.proto == Protocol::Udp {
                                s.relay.send(t)
                            }
                        } else if t.proto == Protocol::Tcp {
                            s.tcp.send(t, peer.rtc.is_connected())
                        } else if udp {
                            s.udp.send_to(&t.contents, t.destination).await.unwrap();
                        }
                    }
                    RtcOutput::Event(RtcEvent::Connected) => s.relay.connected(),
                    RtcOutput::Event(RtcEvent::PeerStats(stats)) if peer.rtc.is_connected() => {
                        if let Some(pair) = stats.selected_candidate_pair {
                            s.relay.selected(pair.local.addr)
                        }
                    }
                    RtcOutput::Event(RtcEvent::MediaData(data)) => {
                        let codec = data.params.spec().codec;
                        let session = peer.crypto.as_mut().unwrap();
                        let plain = session.open(&data.mid, other, codec, &data.data).unwrap();
                        assert!(session.open(&data.mid, other, codec, &data.data).is_none());
                        if codec == Codec::Opus {
                            let packet = arrived(&data, plain);
                            peer.mixer
                                .push(&data.mid, packet, Default::default(), false);
                            peer.mixer.mix_once(Instant::now());
                            s.received[0] = true;
                        } else {
                            assert_eq!(plain, *frame.as_ref().unwrap());
                            s.received[1] = true;
                        }
                    }
                    _ => {}
                }
            }
        }
        if ms >= last_send + 20 {
            last_send = ms
        }
        if sides
            .iter()
            .all(|s| s.received[0] && (frame.is_none() || s.received[1]))
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    for s in &sides {
        assert_eq!(s.tcp.sockets.len(), usize::from(!udp && mode.is_none()));
        assert_eq!(s.received, [true, frame.is_some()]);
    }
    println!(
        "UDP allowed={udp}, SFrame video={}, bidirectional media after {:?}",
        frame.is_some(),
        begin.elapsed()
    );
    drop(sides);
    for task in servers {
        timeout(Duration::from_secs(2), task)
            .await
            .expect("allocation still open after call ended")
            .unwrap();
    }
    server.shutdown().await.unwrap();
}

#[tokio::test]
async fn udp_preferred_and_tcp_fallback() {
    exchange(true, None, None).await;
    exchange(false, None, None).await;
}
/// What starts as a VP8 key frame does.
fn picture() -> Vec<u8> {
    let mut data = vec![0x10, 0x02, 0x00, 0x9d, 0x01, 0x2a, 0x40, 0x01, 0xb4, 0x00];
    data.resize(3_000, 0x55);
    data
}
#[tokio::test]
async fn a_camera_goes_over_tcp_and_through_a_relay() {
    exchange(false, Some(picture()), None).await;
    exchange(false, Some(picture()), Some(Mode::Tcp)).await;
}
#[tokio::test]
#[ignore = "optional system FFmpeg; generated frames only"]
async fn synthetic_video_tcp_sframe() {
    exchange(false, Some(video::keyframe(Codec::Vp8)), None).await;
}

#[tokio::test]
async fn turn_tcp_without_direct_routes() {
    exchange(false, None, Some(Mode::Tcp)).await;
}
#[tokio::test]
async fn turn_udp_without_direct_routes() {
    exchange(false, None, Some(Mode::Udp)).await;
}
#[tokio::test]
#[ignore = "optional system FFmpeg; generated frames only"]
async fn synthetic_video_turn_sframe() {
    exchange(false, Some(video::keyframe(Codec::Vp8)), Some(Mode::Tcp)).await;
}

#[tokio::test]
async fn turn_tls_without_direct_routes() {
    exchange(false, None, Some(Mode::Tls)).await;
}
