//! A call that comes up with the media server's own core, over loopback.
use super::{
    reseat::{Call, Ws, against, no_keys},
    *,
};
use audio::stand_in::{held, say, taken};
use stellarr_media::core::{Core, CoreConfig};
use tokio::net::UdpSocket;

/// The media server at the other end of a call.
struct Far {
    media: UdpSocket,
    core: Core,
    session: String,
    seq: u64,
    tick: tokio::time::Interval,
}
/// What the call did last.
enum Did {
    /// Nothing: ten milliseconds went by.
    Nothing,
    /// A media packet came.
    Sent,
    /// It said how it stands.
    Stands(Value),
    /// It told the window something.
    Told(Update),
}
fn payload(signal: &Value) -> Value {
    serde_json::from_str(signal["args"][0]["payload"].as_str().unwrap()).unwrap()
}
impl Far {
    async fn answer(offer: &Value) -> Self {
        let media = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let config = CoreConfig {
            candidates: vec![media.local_addr().unwrap()],
            receive_label: None,
        };
        let mut core = Core::new(config, "test".into());
        let id = "00000000-0000-4000-8000-000000000001";
        let session = core.create_session(Instant::now(), id, id).unwrap();
        let sdp = payload(offer)["sdp"].as_str().unwrap().to_owned();
        core.offer(Instant::now(), &session.session_id, &sdp)
            .unwrap();
        Self {
            media,
            core,
            session: session.session_id,
            seq: 0,
            tick: tokio::time::interval(Duration::from_millis(10)),
        }
    }
    async fn next(&mut self, ws: &mut Ws, call: &mut Call) -> Did {
        let mut buf = [0; 2048];
        loop {
            for event in self.core.events(Some("test"), self.seq).events {
                self.seq = event.seq;
                let v = serde_json::to_value(&*event).unwrap();
                let signal = json!({"type":"event","name":"MediaSignal","data":{"sessionId":"sid","channelId":"room","protocolVersion":1,"kind":v["kind"],"payload":v["payload"].to_string()}});
                reseat::say(ws, signal).await;
            }
            for t in self.core.take_outgoing() {
                self.media
                    .send_to(&t.contents, t.destination)
                    .await
                    .unwrap();
            }
            tokio::select! {
                _ = self.tick.tick() => {
                    let now = Instant::now();
                    if self.core.poll_timeout().is_some_and(|t| t <= now) {
                        self.core.handle_timeout(now);
                    }
                    return Did::Nothing;
                }
                got = self.media.recv_from(&mut buf) => {
                    let (n, from) = got.unwrap();
                    // RTP, without the RTCP that shares its first bits.
                    let rtp = buf[0] >> 6 == 2 && !(64..96).contains(&(buf[1] & 0x7f));
                    self.core.handle_datagram(Instant::now(), from, &buf[..n]);
                    if rtp {
                        return Did::Sent;
                    }
                }
                message = ws.next() => {
                    let Message::Text(message) = message.unwrap().unwrap() else { continue };
                    let signal: Value = serde_json::from_str(&message).unwrap();
                    if signal["method"] == "SendVoiceSignal" {
                        return Did::Stands(payload(&signal));
                    }
                    let (now, kind) = (Instant::now(), &signal["args"][0]["kind"]);
                    if signal["method"] == "SendMediaSignal" && kind == "offer" {
                        let sdp = payload(&signal)["sdp"].as_str().unwrap().to_owned();
                        self.core.offer(now, &self.session, &sdp).unwrap();
                    }
                }
                Some(event) = call.updates.recv() => {
                    let Event::Voice(update) = event else { continue };
                    assert!(!matches!(update, Update::Failed(..)), "{update:?}");
                    return Did::Told(update);
                }
            }
        }
    }
}

/// How a call was muted on its way up.
struct Way {
    ptt: bool,
    /// Presses of the microphone's button as you join, before the call has
    /// asked for anything, and while it waits for the answer to its offer.
    presses: (usize, usize),
}

/// Longer than an open microphone's seat ever goes without a packet: with
/// nothing to say it sends its own silence.
const SHUT: Duration = Duration::from_millis(600);

/// Brings a call up while a voice speaks into its microphone. Shut, it sends
/// no media at all and holds no microphone, and only then opens. Open, it is
/// heard and told so.
async fn comes_up(way: Way) {
    // An even number of presses leaves the microphone open, as it was.
    let open = (way.presses.0 + way.presses.1).is_multiple_of(2);
    let join = |ui: &mut Controller| {
        if way.ptt {
            ui.toggle_talk_mode();
        }
        ui.select(Some(0));
        (0..way.presses.0).for_each(|_| ui.mute());
    };
    against(join, no_keys, |mut call, _ends, _| async move {
        let mut ws = call.greet().await;
        let [state, offer] = seat_with_offer(&mut ws).await;
        (0..way.presses.1).for_each(|_| call.ui.mute());
        let mut far = Far::answer(&offer).await;
        // Two seconds of a room in which somebody speaks, over and over.
        let voice = audio::room_then_voice(100, 30);
        let mut voice = voice.chunks(480).cycle();
        // Media packets, how many came without the gaps of a quiet seat, and
        // when the last did; what the others are told, when the call came up,
        // and when the button was pressed after that with how much the call
        // had taken from the microphone.
        let (mut sent, mut run, mut last) = (0, 0, Instant::now());
        let mut muted = payload(&state)["muted"].clone();
        let (mut up, mut turned) = (None, None);
        loop {
            match far.next(&mut ws, &mut call).await {
                Did::Nothing => say(voice.next().unwrap()),
                Did::Sent => {
                    sent += 1;
                    let gap = std::mem::replace(&mut last, Instant::now()).elapsed();
                    run = if gap < Duration::from_millis(100) {
                        run + 1
                    } else {
                        1
                    };
                }
                Did::Stands(state) => muted = state["muted"].clone(),
                Did::Told(update) => {
                    let connected = matches!(update, Update::Connected(_));
                    call.ui.update(update);
                    if connected {
                        up = Some(Instant::now());
                        // The key opens nothing under a mute.
                        call.ui.talk(true);
                    }
                }
            }
            if !open && turned.is_none() {
                assert_eq!(sent, 0);
            }
            let Some(up) = up else { continue };
            let heard = run >= 10 && muted == json!(false);
            match (open, turned) {
                (false, None) => {
                    if up.elapsed() > Duration::from_millis(500) {
                        assert_eq!((&muted, held()), (&json!(true), 0));
                        call.ui.mute();
                        turned = Some((Instant::now(), taken()));
                    }
                }
                // The same call is heard once its microphone opens, so the
                // silence was the mute's.
                (false, Some(_)) if heard => break,
                (true, None) if heard => {
                    assert_eq!(held(), 1);
                    call.ui.mute();
                    turned = Some((Instant::now(), taken()));
                }
                // Shut, it takes nothing more from its microphone, so what
                // still arrives was recorded before, whenever it does. Then
                // it falls silent.
                (true, Some((at, before))) => {
                    assert_eq!(taken(), before);
                    if at.elapsed().min(last.elapsed()) > SHUT {
                        assert_eq!((&muted, held()), (&json!(true), 0));
                        break;
                    }
                }
                _ => {}
            }
        }
    })
    .await
}

#[tokio::test]
async fn a_call_is_heard_by_the_chosen_way_of_opening_as_soon_as_it_is_up() {
    // Without a press of the button, or muted and unmuted on the way; in
    // push to talk with its key down.
    for (ptt, presses) in [
        (false, (0, 0)),
        (true, (0, 0)),
        (false, (2, 0)),
        (false, (1, 1)),
    ] {
        comes_up(Way { ptt, presses }).await;
    }
}

#[tokio::test]
async fn a_call_muted_while_connecting_sends_no_sound_at_all_when_it_connects() {
    // At once, or while the offer waits; and in push to talk, where the key
    // opens nothing under it.
    for (ptt, presses) in [
        (false, (1, 0)),
        (false, (0, 1)),
        (true, (1, 0)),
        (true, (0, 1)),
    ] {
        comes_up(Way { ptt, presses }).await;
    }
}

/// The call may be busy when the button is pressed, and then finds the mute and
/// its next look at the microphone waiting together. What was recorded in the
/// meantime is not taken up, whichever it comes to first.
#[tokio::test]
async fn nothing_heard_after_a_mute_is_taken_by_a_call_that_is_late() {
    against(reseat::room, no_keys, |mut call, _ends, _| async move {
        let mut ws = call.greet().await;
        seat_with_offer(&mut ws).await;
        for _ in 0..20 {
            while held() == 0 || taken() == 0 {
                say(&[0.1; 480]);
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            call.ui.mute();
            let before = taken();
            say(&[0.5; 4800]);
            // The call is on this thread too.
            std::thread::sleep(Duration::from_millis(25));
            while held() == 1 {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
            assert_eq!(taken(), before);
            call.ui.mute();
        }
    })
    .await
}

/// A muted call whose camera's button is pressed as it joins. A camera that
/// opens is on for you and, once its pictures go out, for the others, until
/// the button is pressed again. One that gives no picture is told, and the
/// others never hear of it.
async fn camera(source: &str, gives: bool) {
    let join = |ui: &mut Controller| {
        ui.choose_device(DeviceKind::Camera, Some(source));
        ui.select(Some(0));
        ui.mute();
        ui.toggle_camera();
    };
    against(join, no_keys, |mut call, _ends, _| async move {
        let mut ws = call.greet().await;
        let [state, offer] = seat_with_offer(&mut ws).await;
        assert_eq!(payload(&state)["cameraStreamId"], Value::Null);
        let mut far = Far::answer(&offer).await;
        let (mut sent, mut told, mut off) = (0, Value::Null, false);
        loop {
            match far.next(&mut ws, &mut call).await {
                Did::Nothing => {}
                Did::Sent => sent += 1,
                Did::Stands(state) => told = state["cameraStreamId"].clone(),
                Did::Told(Update::VideoError(g, epoch, kind, why)) => {
                    assert!(!gives, "{why}");
                    assert_eq!((kind, why), (Source::Camera, video::NO_PICTURE));
                    call.ui.update(Update::VideoError(g, epoch, kind, why));
                    break;
                }
                Did::Told(update) => _ = call.ui.update(update),
            }
            if !told.is_null() {
                assert_eq!((gives, &told), (true, &json!("camera-1")));
            }
            if off && told.is_null() {
                break;
            }
            if sent > 50 && !told.is_null() && call.ui.camera() && !off {
                call.ui.toggle_camera();
                off = true;
            }
            assert!(gives || !call.ui.camera());
            assert!(gives || sent == 0, "{sent} packets without a picture");
        }
        assert!(!call.ui.camera() && !call.ui.camera_pending());
        assert!(call.ui.current == Some(0) && call.ui.connected && call.ui.muted);
        assert_eq!(call.ui.problem.is_some(), !gives);
    })
    .await
}
#[tokio::test]
#[ignore = "needs FFmpeg"]
async fn synthetic_video_of_the_calls_camera() {
    camera("lavfi:testsrc2=s=320x240:r=24", true).await
}
#[tokio::test]
#[ignore = "needs FFmpeg"]
async fn synthetic_video_that_never_comes() {
    camera("lavfi:testsrc2=s=320x240:r=24,trim=start=1000000", false).await
}
/// Another camera chosen in the call: the one that is on goes on for the
/// others, under the name they know, until the other gives pictures, and
/// stays when that one will not open.
#[tokio::test]
#[ignore = "needs FFmpeg"]
async fn synthetic_video_of_another_camera_chosen_in_the_call() {
    let join = |ui: &mut Controller| {
        ui.choose_device(DeviceKind::Camera, Some("lavfi:testsrc2=s=320x240:r=24"));
        ui.select(Some(0));
        ui.mute();
        ui.toggle_camera();
    };
    against(join, no_keys, |mut call, _ends, _| async move {
        let mut ws = call.greet().await;
        let [_, offer] = seat_with_offer(&mut ws).await;
        let mut far = Far::answer(&offer).await;
        // Those still to be chosen, each with what comes of it.
        let mut next = vec![
            ("lavfi:color=red:s=320x240:r=24", Ok(())),
            ("lavfi:nothing_like_it", Err(video::CAMERA_UNAVAILABLE)),
        ];
        let (mut sent, mut on, mut waits) = (0, false, None);
        while waits.is_some() || !next.is_empty() || sent < 50 {
            match far.next(&mut ws, &mut call).await {
                Did::Nothing => {}
                Did::Sent => sent += 1,
                Did::Stands(state) => {
                    on |= !state["cameraStreamId"].is_null();
                    assert!(!on || state["cameraStreamId"] == "camera-1");
                }
                Did::Told(Update::CameraChanged(g, epoch, became)) => {
                    assert_eq!(Some(became), waits.take());
                    call.ui.update(Update::CameraChanged(g, epoch, became));
                    let why = call.ui.problem.as_ref().map(|p| p.message);
                    assert_eq!(why, became.err());
                    // It goes on from here.
                    sent = 0;
                }
                Did::Told(update) => _ = call.ui.update(update),
            }
            if on
                && call.ui.camera()
                && sent > 50
                && waits.is_none()
                && let Some((camera, became)) = next.pop()
            {
                call.ui.choose_device(DeviceKind::Camera, Some(camera));
                waits = Some(became);
            }
            assert!(!on || call.ui.camera());
        }
        assert!(call.ui.problem.is_none() && call.ui.connected);
    })
    .await
}
