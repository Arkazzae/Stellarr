mod early;
mod loopback;
mod moved;
mod open;
pub(super) mod reseat;
use super::*;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    sync::mpsc,
};
use tokio_tungstenite::{
    accept_hdr_async,
    tungstenite::handshake::server::{Request, Response},
};

/// Two rooms to call from, whose calls open the stand-in's devices.
fn controls() -> (Controller, Receiver) {
    audio::stand_in::install();
    fresh_controller(
        vec![
            Channel {
                id: "room".into(),
                name: "mowa".into(),
            },
            Channel {
                id: "other".into(),
                name: "other".into(),
            },
        ],
        HashMap::new(),
    )
}

#[test]
fn every_call_begins_unmuted_and_deafening_knows_nothing_of_the_mute() {
    let (mut ui, rx) = controls();
    ui.select(Some(0));
    assert!(!rx.borrow().as_ref().unwrap().muted);
    ui.update(Update::Connected(1));
    ui.deafen();
    assert!(rx.borrow().as_ref().is_some_and(|s| !s.muted && s.deaf));
    ui.mute();
    assert!(rx.borrow().as_ref().is_some_and(|s| s.muted && s.deaf));
    ui.deafen();
    assert!(rx.borrow().as_ref().is_some_and(|s| s.muted && !s.deaf));
    // The mute goes with the call it was made in.
    ui.select(Some(1));
    assert!(!ui.muted && !rx.borrow().as_ref().unwrap().muted);
    ui.mute();
    ui.update(Update::Connected(1));
    ui.update(Update::Failed(1, LOST));
    assert!(!ui.connected && ui.current == Some(1) && ui.muted);
    ui.select(None);
    assert!(!ui.muted && rx.borrow().is_none());
    ui.select(Some(5));
    assert!(rx.borrow().is_none());
    drop(ui);
    assert!(rx.has_changed().is_err());
}

#[test]
fn what_is_chosen_while_a_call_connects_stays_once_it_is_up() {
    let target = |rx: &Receiver| rx.borrow().clone().unwrap();
    let state = |rx: &Receiver| (target(rx).muted, target(rx).deaf);
    // Without a call there is nothing to mute.
    let (mut ui, _rx) = controls();
    ui.mute();
    ui.deafen();
    assert!(!ui.muted && !ui.deaf);
    for (presses, chosen) in [
        (
            &[Controller::mute as fn(&mut Controller)][..],
            (true, false),
        ),
        (&[Controller::mute, Controller::mute], (false, false)),
        (&[Controller::deafen], (false, true)),
        (&[Controller::deafen, Controller::deafen], (false, false)),
        (&[Controller::mute, Controller::deafen], (true, true)),
    ] {
        let (mut ui, rx) = controls();
        ui.select(Some(0));
        presses.iter().for_each(|press| press(&mut ui));
        assert_eq!(state(&rx), chosen);
        ui.update(Update::Connected(1));
        assert_eq!((ui.muted, ui.deaf), chosen);
        assert_eq!(state(&rx), chosen);
        // The next call begins unmuted. Only hanging up lets you hear again:
        // not another room, nor an end that was the server's.
        ui.select(Some(1));
        assert_eq!(state(&rx), (false, chosen.1));
        ui.update(Update::Failed(ui.generation, KICKED));
        assert_eq!((ui.current, ui.deaf), (None, chosen.1));
        ui.select(Some(0));
        ui.select(None);
        assert!(!ui.deaf);
    }
    // In push to talk the key works as early, and opens nothing under a mute.
    let (mut ui, rx) = controls();
    let at = Instant::now();
    let sends = |rx: &Receiver| talk::Talk::default().transmits(&target(rx), at);
    ui.toggle_talk_mode();
    ui.select(Some(0));
    assert!(!sends(&rx));
    ui.talk(true);
    assert!(sends(&rx));
    ui.mute();
    ui.update(Update::Connected(1));
    assert!(target(&rx).held && !sends(&rx));
}

#[test]
fn toggles_hand_the_call_their_sounds_once_each() {
    let (mut ui, rx) = controls();
    let sounds = |rx: &Receiver| rx.borrow().as_ref().unwrap().fx.clone();
    ui.select(Some(0));
    // While the call joins they play beside it: it would play them late.
    assert!(ui.chime.is_none());
    ui.mute();
    ui.mute();
    assert!(ui.chime.is_some() && sounds(&rx).is_empty());
    ui.update(Update::Connected(1));
    ui.mute();
    ui.deafen();
    ui.deafen();
    assert_eq!(sounds(&rx), [(1, Fx::Mute), (2, Fx::Mute), (3, Fx::Unmute)]);
    // Only the latest few travel; the call plays each number once.
    ui.mute();
    ui.mute();
    assert_eq!(sounds(&rx).len(), 4);
    assert_eq!(sounds(&rx)[0].0, 2);
    // A new seat starts without the old seat's sounds.
    ui.select(Some(1));
    assert!(sounds(&rx).is_empty());
}

#[test]
fn push_to_talk_keeps_the_microphone_open_behind_the_held_gate() {
    use std::time::Instant;
    use talk::{TAIL, Talk};
    let (mut ui, rx) = controls();
    let target = |rx: &Receiver| rx.borrow().clone().unwrap();
    ui.select(Some(0));
    ui.update(Update::Connected(1));
    ui.toggle_talk_mode();
    let epoch = target(&rx).routes.input_epoch;
    let (at, mut talk) = (Instant::now(), Talk::default());
    // The microphone is open before the first press, behind the gate.
    assert!(!target(&rx).muted && talk.hold(&target(&rx), at) == Some(false));
    ui.talk(true);
    let down = target(&rx);
    talk.follow(false, &down, at);
    assert_eq!(talk.hold(&down, at), Some(true));
    ui.talk(false);
    let up = target(&rx);
    talk.follow(true, &up, at);
    // The microphone stays open; the gate stays open for the tail, then
    // holds. The others are told of no mute between presses.
    assert!(!up.muted);
    assert_eq!(talk.hold(&up, at + TAIL / 2), Some(true));
    assert_eq!(talk.hold(&up, at + TAIL), Some(false));
    assert!(!talk.transmits(&up, at + TAIL));
    // Presses never reopen the device.
    assert_eq!(up.routes.input_epoch, epoch);
    // Leaving the window lets go at once, tail and all.
    ui.talk(true);
    talk.follow(false, &target(&rx), at);
    ui.stop_talking();
    let cut = target(&rx);
    talk.follow(true, &cut, at);
    assert!(!cut.held && talk.hold(&cut, at) == Some(false));
    // Voice activity holds nothing.
    ui.toggle_talk_mode();
    let open = target(&rx);
    assert!(talk.hold(&open, at).is_none() && talk.transmits(&open, at));
    // A new seat waits for a press again.
    ui.toggle_talk_mode();
    ui.talk(true);
    ui.select(Some(1));
    assert!(!target(&rx).held && !target(&rx).muted);
}

#[test]
fn in_push_to_talk_the_button_is_the_mute_and_the_key_only_the_gate() {
    use std::time::Instant;
    use talk::Talk;
    let (mut ui, rx) = controls();
    let target = |rx: &Receiver| rx.borrow().clone().unwrap();
    let at = Instant::now();
    let sends = |t: &Target| {
        let mut talk = Talk::default();
        talk.follow(false, t, at);
        talk.transmits(t, at)
    };
    ui.toggle_talk_mode();
    ui.select(Some(0));
    ui.update(Update::Connected(1));
    // The seat starts without a mute, and still sends nothing by itself.
    assert!(!ui.muted && !sends(&target(&rx)));
    ui.talk(true);
    assert!(!ui.muted && sends(&target(&rx)));
    // The mute shuts it under the held key, and the others are told.
    ui.mute();
    assert!(ui.muted && !sends(&target(&rx)) && target(&rx).muted);
    // Coming up while muted leaves no tail for the unmute to find.
    let mut talk = Talk::default();
    ui.talk(false);
    talk.follow(true, &target(&rx), at);
    ui.mute();
    talk.follow(false, &target(&rx), at);
    assert!(!ui.muted && !talk.transmits(&target(&rx), at));
    // A press while muted opens nothing, nor does it lift the mute.
    ui.mute();
    ui.talk(true);
    assert!(ui.muted && !sends(&target(&rx)));
    // Unmuting under the held key lets the voice through at once.
    ui.mute();
    assert!(sends(&target(&rx)));
    // Deafening leaves the held key and the mute as they were.
    ui.deafen();
    assert!(target(&rx).deaf && sends(&target(&rx)));
    assert!(!target(&rx).muted, "the others hear a voice");
    ui.talk(false);
    ui.talk(true);
    assert!(sends(&target(&rx)));
    ui.deafen();
    assert!(!ui.muted && sends(&target(&rx)));
    // Another way of opening it changes nothing of the mute.
    ui.toggle_talk_mode();
    assert!(!ui.muted && sends(&target(&rx)));
    ui.mute();
    for _ in 0..2 {
        ui.toggle_talk_mode();
        assert!(ui.muted && !sends(&target(&rx)));
    }
}

#[test]
fn a_device_the_call_gave_up_is_forgotten_and_the_microphones_told() {
    use problem::Kind;
    let (mut ui, rx) = controls();
    ui.routes.selected = [Some("Headset".into()), Some("Speakers".into()), None];
    ui.select(Some(0));
    ui.update(Update::Connected(1));
    // The speaker gives way without a word, as on the web.
    ui.update(Update::Device(1, DeviceKind::Speaker, Fallback::Switched));
    assert_eq!(ui.routes.selected[1], None);
    assert!(ui.problem.is_none());
    // So does the camera, which goes on as the one it was.
    ui.routes.selected[2] = Some("Webcam".into());
    ui.capture(Some(Source::Camera));
    let running = ui.capture.clone().unwrap();
    ui.update(Update::Device(1, DeviceKind::Camera, Fallback::Switched));
    let sent = rx.borrow().clone().unwrap();
    assert!(sent.routes.selected[2].is_none() && ui.problem.is_none());
    assert!(Arc::ptr_eq(&running, &sent.capture.unwrap()) && !running.revoked());
    ui.capture(None);
    // The microphone's switch is told, the call going on.
    ui.update(Update::Device(
        1,
        DeviceKind::Microphone,
        Fallback::Switched,
    ));
    let sent = rx.borrow().clone().unwrap();
    assert_eq!(sent.routes.selected[..2], [None, None]);
    let p = ui.problem.clone().unwrap();
    assert_eq!(
        (p.kind, p.message, &p.seat),
        (Kind::Mic, problem::SWITCHED, &None)
    );
    assert!(p.specific() && ui.current.is_some());
    // Nothing opening is told until a device opens again.
    ui.update(Update::Device(
        1,
        DeviceKind::Microphone,
        Fallback::Unavailable,
    ));
    let told = |ui: &Controller| ui.problem.as_ref().map(|p| p.message);
    assert_eq!(told(&ui), Some(problem::NO_MICROPHONE));
    ui.update(Update::Device(1, DeviceKind::Speaker, Fallback::Back));
    assert!(ui.problem.is_some());
    ui.update(Update::Device(1, DeviceKind::Microphone, Fallback::Back));
    assert!(ui.problem.is_none() && ui.current.is_some());
    // An older seat's word changes nothing.
    ui.update(Update::Device(
        0,
        DeviceKind::Microphone,
        Fallback::Unavailable,
    ));
    assert!(ui.problem.is_none());
}

#[test]
fn a_microphone_that_will_not_open_leaves_the_choice_on_the_one_before() {
    let (mut ui, rx) = controls();
    ui.routes.selected[0] = Some("Headset".into());
    ui.select(Some(0));
    ui.update(Update::Connected(1));
    ui.update(Update::Device(1, DeviceKind::Microphone, Fallback::Back));
    let kept = |kind, tried: &str, device: &str| {
        let [tried, device] = [tried, device].map(|name| Some(name.to_owned()));
        Update::Device(1, kind, Fallback::Kept { tried, device })
    };
    ui.choose_device(DeviceKind::Microphone, Some("USB"));
    ui.update(kept(DeviceKind::Microphone, "USB", "Headset"));
    let sent = rx.borrow().clone().unwrap();
    assert_eq!(sent.routes.selected[0].as_deref(), Some("Headset"));
    let p = ui.problem.clone().unwrap();
    assert_eq!((p.message, &p.seat), (problem::KEPT, &None));
    assert!(ui.without_mic().is_none() && ui.current.is_some());
    // Trying another takes the notice away, and an answer to the one before
    // it does not undo that choice.
    ui.choose_device(DeviceKind::Microphone, Some("USB"));
    assert!(ui.problem.is_none());
    ui.choose_device(DeviceKind::Microphone, Some("Desk"));
    ui.update(kept(DeviceKind::Microphone, "USB", "Headset"));
    assert_eq!(ui.chosen_device(DeviceKind::Microphone), Some("Desk"));
    assert!(ui.problem.is_none());
    // The speaker's is only remembered.
    ui.choose_device(DeviceKind::Speaker, Some("Desk"));
    ui.update(kept(DeviceKind::Speaker, "Desk", "Screen"));
    assert_eq!(ui.chosen_device(DeviceKind::Speaker), Some("Screen"));
    assert!(ui.problem.is_none());
}

/// The call tells once that no microphone opens. What the person sees goes on
/// saying it, whatever else goes wrong and is put right meanwhile.
#[test]
fn nobody_hearing_you_is_told_until_a_microphone_opens() {
    use problem::Kind;
    let (mut ui, _rx) = controls();
    let mic = |change| Update::Device(1, DeviceKind::Microphone, change);
    let told = |ui: &Controller| ui.problem.as_ref().map(|p| p.message);
    ui.select(Some(0));
    ui.update(Update::Connected(1));
    // A refusal says where to allow it, and the call goes on.
    ui.update(mic(Fallback::Denied));
    let p = ui.problem.clone().unwrap();
    assert!(p.denied() && p.specific() && p.seat.is_none() && ui.current.is_some());
    // Another one chosen that does not open gives way to the system's, which
    // does not open either.
    ui.update(mic(Fallback::Switched));
    assert_eq!(told(&ui), Some(DENIED));
    // A camera that fails takes the notice, until it is tried again.
    ui.capture(Some(Source::Camera));
    let failed = Update::VideoError(1, ui.video_epoch, Source::Camera, video::ERROR);
    ui.update(failed);
    assert_eq!(ui.problem.as_ref().map(|p| p.kind), Some(Kind::Camera));
    ui.capture(Some(Source::Camera));
    assert_eq!(told(&ui), Some(DENIED));
    // So do a lost media session and a lost connection.
    ui.update(Update::MediaLost(1));
    assert_eq!(told(&ui), Some(problem::MEDIA_LOST));
    ui.rejoin();
    assert_eq!(told(&ui), Some(DENIED));
    ui.update(Update::MediaLost(1));
    ui.update(Update::Connected(1));
    assert_eq!(told(&ui), Some(DENIED));
    ui.update(Update::RejoinFailed(1));
    ui.update(Update::Reconnecting(1, false));
    assert_eq!(told(&ui), Some(DENIED));
    // The room a moderator moves the call to hears no more of it.
    ui.update(Update::Moved(1, "other".into()));
    assert_eq!(told(&ui), Some(DENIED));
    ui.update(mic(Fallback::Back));
    assert!(ui.problem.is_none());
    ui.update(Update::MediaLost(1));
    ui.rejoin();
    assert!(ui.problem.is_none());
    // The next call begins with a microphone of its own.
    ui.update(mic(Fallback::Unavailable));
    assert_eq!(told(&ui), Some(problem::NO_MICROPHONE));
    ui.select(Some(1));
    assert!(ui.problem.is_none() && ui.without_mic().is_none());
}

/// Put away, the notice stays away while the call tries by itself, and the
/// microphone's button goes on saying it.
#[test]
fn a_missing_devices_notice_stays_put_away_until_there_is_news() {
    let (mut ui, rx) = controls();
    let hear = |ui: &mut Controller, kind, change| _ = ui.update(Update::Device(1, kind, change));
    let (mic, speaker) = (DeviceKind::Microphone, DeviceKind::Speaker);
    let told = |ui: &Controller| ui.problem.as_ref().map(|p| p.message);
    ui.select(Some(0));
    ui.update(Update::Connected(1));
    // With neither, the microphone goes first and the speaker after it.
    hear(&mut ui, speaker, Fallback::Unavailable);
    assert_eq!(told(&ui), Some(problem::NO_SPEAKER));
    hear(&mut ui, mic, Fallback::Late);
    assert_eq!(told(&ui), Some(problem::LATE));
    ui.put_away();
    assert_eq!(told(&ui), Some(problem::NO_SPEAKER));
    ui.put_away();
    assert!(told(&ui).is_none() && ui.silent());
    // Neither another trouble's end nor what the dock is done with brings
    // them back.
    ui.update(Update::MediaLost(1));
    ui.update(Update::Connected(1));
    ui.passed();
    assert!(told(&ui).is_none());
    // Pressing the button tries again and mutes nothing. What comes of that
    // is told.
    let epoch = |rx: &Receiver| rx.borrow().as_ref().unwrap().routes.input_epoch;
    let before = epoch(&rx);
    ui.press_microphone();
    assert!(!ui.muted && epoch(&rx) != before && ui.fx.is_empty());
    hear(&mut ui, mic, Fallback::Unavailable);
    assert_eq!(told(&ui), Some(problem::NO_MICROPHONE));
    // Muted, or deafened, you need no such word, not even one on its way.
    ui.mute();
    hear(&mut ui, mic, Fallback::Unavailable);
    assert!(told(&ui).is_none() && ui.without_mic().is_none() && ui.muted);
    ui.deafen();
    hear(&mut ui, speaker, Fallback::Unavailable);
    assert!(told(&ui).is_none());
}

/// You are heard once a microphone opens, and hear so. A mute of yours
/// stands, whatever is plugged in, and unmuting without a microphone does not
/// pretend that you are heard.
#[test]
fn a_microphone_that_appears_is_heard_unless_you_are_muted() {
    let (mut ui, _rx) = controls();
    let mic = |change| Update::Device(1, DeviceKind::Microphone, change);
    ui.select(Some(0));
    ui.update(Update::Connected(1));
    ui.update(mic(Fallback::Unavailable));
    ui.talk(true);
    assert!(ui.silent() && !ui.muted && !ui.talking());
    ui.update(mic(Fallback::Back));
    assert!(!ui.silent() && ui.problem.is_none());
    let sounds = |ui: &Controller| ui.fx.iter().map(|(_, fx)| *fx).collect::<Vec<_>>();
    assert_eq!(sounds(&ui), [Fx::Unmute]);
    ui.update(mic(Fallback::Unavailable));
    ui.mute();
    assert_eq!(sounds(&ui), [Fx::Unmute, Fx::Mute]);
    ui.mute();
    assert!(ui.silent() && !ui.muted);
    assert_eq!(sounds(&ui).len(), 2);
    // The button is the mute again with one that works.
    ui.update(mic(Fallback::Back));
    ui.press_microphone();
    assert!(ui.muted);
    ui.update(mic(Fallback::Back));
    assert!(ui.muted && ui.silent());
    // The key opens the microphone in push to talk, with no sound of its own.
    ui.mute();
    ui.toggle_talk_mode();
    ui.update(mic(Fallback::Unavailable));
    let before = ui.fx_seq;
    ui.talk(true);
    assert!(!ui.talking());
    ui.update(mic(Fallback::Back));
    assert!(ui.talking() && ui.fx_seq == before);
}

#[test]
fn a_microphone_gone_while_muted_is_forgotten_without_a_word() {
    let (mut ui, rx) = controls();
    ui.routes.selected = [Some("Headset".into()), Some("Speakers".into()), None];
    ui.select(Some(0));
    ui.update(Update::Connected(1));
    ui.update(Update::Device(
        1,
        DeviceKind::Microphone,
        Fallback::Forgotten,
    ));
    let sent = rx.borrow().clone().unwrap();
    assert_eq!(
        sent.routes.selected[..2],
        [None, Some("Speakers".to_string())]
    );
    assert!(ui.problem.is_none() && ui.current.is_some());
}

#[test]
fn message_sounds_and_the_ring_play_during_a_call() {
    use audio::memo::AlertRoute::{Call, Tap};
    let (mut ui, rx) = controls();
    let last = |rx: &Receiver| rx.borrow().as_ref().unwrap().fx.last().map(|f| f.1);
    assert_eq!((ui.alert_route(false), ui.alert_route(true)), (Tap, Tap));
    // While the call joins, a queued sound would come late.
    ui.select(Some(0));
    assert_eq!(ui.alert_route(false), Tap);
    ui.update(Update::Connected(1));
    // Up, a message joins the call's own sounds; the ring loops on its own.
    assert_eq!((ui.alert_route(false), ui.alert_route(true)), (Call, Tap));
    assert!(ui.alert(false).is_ok());
    assert_eq!(last(&rx), Some(Fx::Notification));
    // Deafened, it still sounds, as the web's clips ignore deafening, and
    // a second message starts it over.
    ui.deafen();
    ui.alert(false).unwrap();
    let fx = rx.borrow().as_ref().unwrap().fx.clone();
    assert_eq!(&fx[fx.len() - 2..], [(2, Fx::Mute), (3, Fx::Notification)]);
    ui.alert(false).unwrap();
    assert_eq!(
        rx.borrow().as_ref().unwrap().fx.last(),
        Some(&(4, Fx::Notification))
    );
    ui.select(None);
    assert_eq!(ui.alert_route(false), Tap);
}

#[test]
fn a_failed_seat_keeps_its_problem_until_tried_again() {
    use problem::{Kind, Seat};
    let (mut ui, rx) = controls();
    ui.select(Some(1));
    ui.update(Update::Failed(1, LOST));
    let p = ui.problem.clone().unwrap();
    assert_eq!(
        (p.kind, p.seat),
        (Kind::Transport, Some(Seat::Room("other".into())))
    );
    assert!(rx.borrow().is_none() && ui.current.is_none());
    ui.rejoin();
    assert!(ui.problem.is_none() && ui.current == Some(1));
    // A camera that failed stays told until the camera is tried again.
    ui.update(Update::Connected(ui.generation));
    ui.update(Update::VideoError(
        ui.generation,
        ui.video_epoch,
        Source::Camera,
        video::CAMERA_LOST,
    ));
    assert_eq!(ui.problem.as_ref().map(|p| p.kind), Some(Kind::Camera));
    ui.capture(Some(Source::Camera));
    assert!(ui.problem.is_none());
    // A private call comes back as the same call.
    ui.call("dm", "Mira", "peer", false);
    ui.update(Update::Failed(ui.generation, KICKED));
    assert!(ui.problem.as_ref().is_some_and(|p| p.server_ended()));
    ui.rejoin();
    assert_eq!(ui.direct(), Some("dm"));
    ui.select(None);
    assert!(ui.problem.is_none());
}

#[test]
fn sound_that_does_not_arrive_is_told_until_it_does() {
    use problem::Kind;
    let (mut ui, _rx) = controls();
    ui.select(Some(0));
    ui.update(Update::Connected(1));
    let kind = |ui: &Controller| ui.problem.as_ref().map(|p| p.kind);
    ui.update(Update::Unheard(1, true));
    assert_eq!(kind(&ui), Some(Kind::Unheard));
    // Reconnecting is offered, and the call goes on meanwhile.
    let seat = ui.problem.as_ref().unwrap().seat.clone();
    assert!(seat == Some(problem::Seat::Room("room".into())) && ui.unheard());
    ui.update(Update::Unheard(1, false));
    assert!(kind(&ui).is_none() && !ui.unheard());
    // A camera's trouble keeps the notice until it is tried again, and is
    // not taken away with this one.
    let failed = Update::VideoError(1, ui.video_epoch, Source::Camera, video::ERROR);
    ui.update(failed);
    ui.update(Update::Unheard(1, true));
    assert_eq!(kind(&ui), Some(Kind::Camera));
    ui.update(Update::Unheard(1, false));
    assert_eq!(kind(&ui), Some(Kind::Camera));
    ui.update(Update::Unheard(1, true));
    ui.capture(Some(Source::Camera));
    ui.update(Update::Unheard(1, true));
    assert_eq!(kind(&ui), Some(Kind::Unheard));
    // Reconnecting takes the notice away, and it is told again should the
    // sound still not come.
    ui.rejoin();
    assert!(kind(&ui).is_none());
    ui.update(Update::Unheard(1, true));
    assert_eq!(kind(&ui), Some(Kind::Unheard));
    // Another seat starts with nothing said, and hears nothing of the old.
    ui.select(Some(1));
    assert!(kind(&ui).is_none() && !ui.unheard());
    ui.update(Update::Unheard(1, true));
    assert!(kind(&ui).is_none() && !ui.unheard());
}

#[derive(Clone, Copy)]
enum End {
    Denied,
    Malformed,
    Kick,
    Replaced,
    Revoked,
    AuthLost,
    Permissions,
    Leave,
    Switch,
    Locked,
    Keyed,
    Ended,
    AccountChanged,
}

#[allow(clippy::result_large_err)]
async fn exercise(end: End) {
    let socket = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let api = Api {
        origin: format!("http://{}", socket.local_addr().unwrap()),
        cookie: "mock=only".parse().unwrap(),
        server: "srv".into(),
        client: Default::default(),
    };
    let (mut ui, rx) = controls();
    let (events, mut updates) = mpsc::channel(10);
    let output = Output {
        events,
        wake: Box::new(|| {}),
    };
    let mail = outbox::Outbox::default();
    if matches!(
        end,
        End::Locked | End::Keyed | End::Ended | End::AccountChanged
    ) {
        ui.call("dm", "Mira", "peer", true);
    } else {
        ui.select(Some(0));
    }
    let (ends, keys) = watch::channel(());
    // The chat task answers for the conversation's keys: with the epoch the
    // next message would go under, or a refusal, as for a safety code that
    // changed. The first answer starts the call; later ones follow its keys.
    let epoch = |id: &str, sequence: u64| {
        json!({
            "encryption": {"state": "on", "currentEpochId": id},
            "currentEpoch": {"id": id, "sequence": sequence},
        })
    };
    let directory = epoch("now", 3);
    let (requests, mut asked) = mpsc::channel::<crate::e2ee::CallKeys>(1);
    let (told, mut questions) = mpsc::unbounded_channel();
    let answer = async {
        let mut n = 0;
        while let Some(ask) = asked.recv().await {
            use crate::e2ee::CallKeys::{Epoch, Start};
            let (Start(id, peer, reply) | Epoch(id, peer, reply)) = ask else {
                panic!("a plain call in an encrypted test")
            };
            assert_eq!((id.as_str(), peer.as_str()), ("dm", "peer"));
            n += 1;
            let _ = reply.send(match (end, n) {
                (End::Keyed | End::Ended, 1) => Ok(Arc::new(crate::e2ee::Epoch::sample(
                    "dm",
                    "me",
                    "peer",
                    directory.clone(),
                ))),
                (End::Keyed, 2) => Ok(Arc::new(crate::e2ee::Epoch::sample(
                    "dm",
                    "me",
                    "peer",
                    epoch("later", 4),
                ))),
                _ => Err(crate::encryption::CODE_CHANGED),
            });
            let _ = told.send(n);
        }
        std::future::pending::<()>().await
    };
    let hub = async {
        let (tcp, _) = socket.accept().await.unwrap();
        let mut ws = accept_hdr_async(tcp, |req: &Request, mut resp: Response| {
            assert_eq!(req.uri(), "/hubs/app?serverId=srv");
            assert_eq!(req.headers()["cookie"], "mock=only");
            resp.headers_mut()
                .insert("sec-websocket-protocol", "stellarr.v1".parse().unwrap());
            Ok(resp)
        })
        .await
        .unwrap();
        if matches!(end, End::AccountChanged) {
            ws.send(Message::text(
                r#"{"type":"event","name":"EncryptionAccountChanged","data":{}}"#,
            ))
            .await
            .unwrap();
            assert!(matches!(
                updates.recv().await,
                Some(Event::Voice(Update::Failed(1, LOST)))
            ));
            return;
        }
        ws.send(Message::text(r#"{"type":"ready"}"#)).await.unwrap();
        if matches!(end, End::Keyed | End::Ended) {
            assert_eq!(questions.recv().await, Some(1));
            // The keys are checked against the server's before the seat.
            let (mut http, _) = socket.accept().await.unwrap();
            let (mut request, mut chunk) = (Vec::new(), [0; 1024]);
            while !request.ends_with(b"\r\n\r\n") {
                let n = http.read(&mut chunk).await.unwrap();
                assert!(n > 0);
                request.extend_from_slice(&chunk[..n]);
            }
            let request = String::from_utf8(request).unwrap();
            assert!(request.starts_with("GET /api/social/conversations/dm/encryption/keys "));
            let body = directory.to_string();
            let reply = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
            http.write_all(reply.as_bytes()).await.unwrap();
            // The seat is taken under that epoch, and its own echo asks
            // for nothing.
            let created = |id: &str| {
                json!({"type":"event","name":"DirectEncryptionEpochCreated","data":{"conversationId":"dm","epoch":{"id":id}}}).to_string()
            };
            for (id, method) in [
                (1, "JoinVoice"),
                (2, "OpenMediaSession"),
                (3, "SendVoiceSignal"),
                (4, "SendMediaSignal"),
            ] {
                let message = ws.next().await.unwrap().unwrap();
                let req: Value = serde_json::from_str(message.to_text().unwrap()).unwrap();
                assert_eq!((&req["id"], &req["method"]), (&json!(id), &json!(method)));
                if id == 1 {
                    ws.send(Message::text(created("now"))).await.unwrap();
                }
                if id < 3 {
                    assert_eq!(req["args"], json!(["dm"]));
                    let value = if id == 1 {
                        json!(null)
                    } else {
                        json!({"sessionId":"sid"})
                    };
                    let result = json!({"type":"result","id":id,"value":value});
                    ws.send(Message::text(result.to_string())).await.unwrap();
                }
            }
            let quiet = timeout(Duration::from_millis(300), questions.recv()).await;
            assert!(quiet.is_err(), "{quiet:?}");
            if matches!(end, End::Ended) {
                // This device's keys went: the call ends.
                ends.send_replace(());
                let Some(Event::Voice(Update::Failed(1, reason))) =
                    past_opening(&mut updates).await
                else {
                    panic!()
                };
                assert_eq!(reason, LOST);
                return;
            }
            // Someone else's epoch and changed keys each ask for the epoch
            // the next message would take, as the web's call does; a
            // refusal keeps the epoch it has, and the call goes on.
            ws.send(Message::text(created("later"))).await.unwrap();
            assert_eq!(questions.recv().await, Some(2));
            let changed = json!({"type":"event","name":"DirectEncryptionKeysChanged","data":{"conversationId":"dm","userId":"peer"}});
            ws.send(Message::text(changed.to_string())).await.unwrap();
            assert_eq!(questions.recv().await, Some(3));
            while let Ok(update) = updates.try_recv() {
                assert!(matches!(update, Event::Voice(Update::Opening(..))));
            }
            // Switching encryption off, or the other side saying it does not
            // encrypt, leaves it on the epoch it has, as the web's
            // (callCrypto.ts 13–14).
            let off = json!({"type":"event","name":"DirectEncryptionChanged","data":{"conversationId":"dm","encryption":{"state":"off"}}});
            ws.send(Message::text(off.to_string())).await.unwrap();
            let plain = json!({"type":"event","name":"VoiceSignal","data":{"channelId":"dm","fromUserId":"peer","kind":"state","protocolVersion":1,"payload":json!({"encrypted":false}).to_string()}});
            ws.send(Message::text(plain.to_string())).await.unwrap();
            let quiet = tokio::time::sleep(Duration::from_millis(300));
            tokio::pin!(quiet);
            loop {
                tokio::select! {
                    _ = &mut quiet => break,
                    update = updates.recv() => {
                        assert!(!matches!(update, Some(Event::Voice(Update::Failed(..)))), "{update:?}");
                    }
                }
            }
            assert!(questions.try_recv().is_err());
            // Only this device's keys going ends it.
            ends.send_replace(());
            let Some(Event::Voice(Update::Failed(1, reason))) = past_opening(&mut updates).await
            else {
                panic!()
            };
            assert_eq!(reason, LOST);
            return;
        }
        if matches!(end, End::Locked) {
            // No keys to send with. The worker must not attempt a plain seat
            // or signal, and says why the keys were refused.
            assert!(matches!(
                past_opening(&mut updates).await,
                Some(Event::Voice(Update::Failed(
                    1,
                    crate::encryption::CODE_CHANGED
                )))
            ));
            assert!(!matches!(ws.next().await, Some(Ok(Message::Text(_)))));
            // Nor is a microphone opened for a call that has no keys.
            assert_eq!(audio::stand_in::opened(), 0);
            return;
        }
        let clock = ws.next().await.unwrap().unwrap();
        let clock: Value = serde_json::from_str(clock.to_text().unwrap()).unwrap();
        assert_eq!(clock["method"], "GetRtcClock");
        assert_eq!(clock["args"], json!([]));
        ws.send(Message::text(
            json!({"type":"result","id":1,"value":board::now_ms()}).to_string(),
        ))
        .await
        .unwrap();
        for (i, method) in [
            "JoinVoice",
            "OpenMediaSession",
            "SendVoiceSignal",
            "SendMediaSignal",
        ]
        .iter()
        .enumerate()
        {
            let message = ws.next().await.unwrap().unwrap();
            let req: Value = serde_json::from_str(message.to_text().unwrap()).unwrap();
            assert_eq!(req["method"], *method);
            assert_eq!(req["id"], i + 2);
            // Open from before the seat is asked for.
            assert_eq!(audio::stand_in::held(), 1);
            if i < 2 {
                assert_eq!(req["args"], json!(["room"]));
            }
            if i == 0 {
                if matches!(end, End::Denied) {
                    ws.send(Message::text(r#"{"type":"error","id":2}"#))
                        .await
                        .unwrap();
                    break;
                }
                ws.send(Message::text(r#"{"type":"event","name":"VoiceParticipantChanged","data":{"channelId":"room","participants":[],"sequence":5}}"#)).await.unwrap();
                ws.send(Message::text(r#"{"type":"event","name":"VoiceChannelMoved","data":{"fromChannelId":"other","toChannelId":"room"}}"#)).await.unwrap();
                for name in [
                    "PermissionsChanged",
                    "ChannelAccessChanged",
                    "ServerAccessRevoked",
                ] {
                    ws.send(Message::text(
                        json!({"type":"event","name":name,"data":{"serverId":"another"}})
                            .to_string(),
                    ))
                    .await
                    .unwrap();
                }
                ws.send(Message::text(r#"{"type":"ping"}"#)).await.unwrap();
                ws.send(Message::text(r#"{"type":"result","id":2,"value":null}"#))
                    .await
                    .unwrap();
            } else if i == 1 {
                if matches!(end, End::Malformed) {
                    ws.send(Message::text(
                        r#"{"type":"result","id":3,"value":{"sessionId":false}}"#,
                    ))
                    .await
                    .unwrap();
                    break;
                }
                ws.send(Message::text(
                    r#"{"type":"result","id":3,"value":{"sessionId":"sid"}}"#,
                ))
                .await
                .unwrap();
            } else {
                let signal = &req["args"][0];
                assert_eq!(signal["channelId"], "room");
                assert_eq!(signal["protocolVersion"], 1);
                let payload: Value =
                    serde_json::from_str(signal["payload"].as_str().unwrap()).unwrap();
                if i == 2 {
                    assert_eq!(payload["muted"], false);
                } else {
                    assert_eq!(signal["sessionId"], "sid");
                    assert_eq!(signal["kind"], "offer");
                    assert!(payload["sdp"].as_str().unwrap().contains("m=audio"));
                    match end{
                        End::Replaced=>ws.send(Message::text(r#"{"type":"event","name":"VoiceSessionReplaced","data":{"channelId":"room"}}"#)).await.unwrap(),
                        End::Revoked=>ws.send(Message::text(r#"{"type":"event","name":"VoiceChannelKicked","data":{"channelId":"room","reason":"access-revoked"}}"#)).await.unwrap(),
                        End::Kick=>ws.send(Message::text(r#"{"type":"event","name":"VoiceChannelKicked","data":{"channelId":"room"}}"#)).await.unwrap(),
                        End::Permissions=>ws.send(Message::text(r#"{"type":"event","name":"PermissionsChanged","data":{"serverId":"srv"}}"#)).await.unwrap(),
                        End::AuthLost=>ws.send(Message::text(r#"{"type":"event","name":"SessionEnded","data":{}}"#)).await.unwrap(),
                        End::Leave|End::Switch=>{
                            ui.select(if matches!(end,End::Leave){None}else{Some(1)});
                            assert!(!matches!(ws.next().await,Some(Ok(Message::Text(_)))));
                            assert_eq!(audio::stand_in::held(),0);
                            if matches!(end,End::Switch){let _new_socket=socket.accept().await.unwrap();}
                            return
                        }
                        _=>unreachable!()
                    }
                }
            }
        }
        let Some(Event::Voice(Update::Failed(1, reason))) = past_opening(&mut updates).await else {
            panic!()
        };
        assert_eq!(
            reason,
            match end {
                End::Denied => CONNECT,
                End::Malformed => INVALID,
                End::Kick => KICKED,
                End::Replaced => REPLACED,
                End::Revoked | End::Permissions => REVOKED,
                _ => LOST,
            }
        );
        // The socket and the microphone close before the UI acknowledges the
        // failure, and a press still on its way opens neither again.
        assert_eq!(audio::stand_in::held(), 0);
        if matches!(end, End::Kick | End::Replaced | End::Revoked) {
            assert!(!matches!(ws.next().await, Some(Ok(Message::Text(_)))));
            ui.update(Update::Connected(1));
            ui.mute();
            ui.mute();
            assert!(
                timeout(Duration::from_millis(50), socket.accept())
                    .await
                    .is_err()
            );
            assert_eq!(audio::stand_in::held(), 0);
        }
        assert_eq!(ui.update(Update::Failed(1, reason)), Some(reason));
        assert!(ui.current.is_none() && !ui.muted);
    };
    tokio::select! {
        _=run_calls(Arc::new(api),rx,&mail,keys,requests)=>panic!(),
        _=mail.forward(&output)=>unreachable!(),
        _=answer=>panic!(),
        _=hub=>{},
        _=tokio::time::sleep(Duration::from_secs(60))=>panic!("hub timeout")
    }
}
#[tokio::test]
async fn hub_wire_and_cleanup() {
    for mode in [
        End::Denied,
        End::Malformed,
        End::Kick,
        End::Replaced,
        End::Revoked,
        End::AuthLost,
        End::Permissions,
        End::Leave,
        End::Switch,
        End::Locked,
        End::Keyed,
        End::Ended,
        End::AccountChanged,
    ] {
        exercise(mode).await
    }
}

#[test]
fn a_media_server_lost_for_good_keeps_the_seat_until_you_reconnect() {
    let (mut ui, rx) = controls();
    let generation = |rx: &Receiver| rx.borrow().as_ref().map(|t| t.generation);
    ui.select(Some(0));
    ui.update(Update::Connected(1));
    // As the web's: the notice offers the seat back, and the call stays.
    assert_eq!(ui.update(Update::MediaLost(1)), None);
    let p = ui.problem.clone().unwrap();
    assert_eq!(p.kind, problem::Kind::Transport);
    assert_eq!(p.message, problem::MEDIA_LOST);
    assert_eq!(p.seat, Some(problem::Seat::Room("room".into())));
    assert!(ui.current == Some(0) && ui.connected && generation(&rx) == Some(1));
    // A session that comes up after all takes the notice away.
    ui.update(Update::Connected(1));
    assert!(ui.problem.is_none());
    // Reconnecting repairs the call in its seat: it is never left, and the
    // mute stays as it was.
    let repairs = |rx: &Receiver| rx.borrow().as_ref().map(|t| t.repairs);
    ui.mute();
    ui.update(Update::MediaLost(1));
    ui.rejoin();
    assert!(ui.problem.is_none() && !ui.media_lost() && ui.current == Some(0));
    assert!(ui.connected && ui.muted);
    assert_eq!((generation(&rx), repairs(&rx)), (Some(1), Some(1)));
    // So is a private call, encrypted or not.
    for encrypted in [false, true] {
        ui.call("dm", "Mira", "peer", encrypted);
        let g = ui.generation;
        ui.mute();
        ui.update(Update::MediaLost(g));
        // An older seat's word changes nothing.
        ui.update(Update::MediaLost(g - 1));
        ui.rejoin();
        assert_eq!((ui.direct(), ui.rooms.len()), (Some("dm"), 3));
        assert!(ui.problem.is_none() && ui.muted && generation(&rx) == Some(g));
        // One that ended is called again, and begins as any call does.
        ui.update(Update::Failed(g, LOST));
        ui.rejoin();
        assert_eq!((ui.direct(), ui.encrypted()), (Some("dm"), encrypted));
        assert!(!ui.muted && generation(&rx) > Some(g));
    }
}

#[test]
fn the_servers_lists_leave_the_people_of_a_private_call() {
    let (mut ui, _rx) = controls();
    let seat = |id: &str| Member {
        user_id: id.into(),
        ..Default::default()
    };
    ui.call("dm", "Mira", "peer", false);
    ui.members.insert("dm".into(), vec![seat("peer")]);
    ui.members.insert("room".into(), vec![seat("gone")]);
    ui.seat_lists(HashMap::from([("other".into(), vec![seat("ala")])]));
    assert_eq!(ui.participants()[0].user_id, "peer");
    assert_eq!(ui.members["other"][0].user_id, "ala");
    assert!(!ui.members.contains_key("room"));
    // Of a room of the server's, only what the server lists stays.
    ui.select(Some(1));
    ui.seat_lists(HashMap::new());
    assert!(ui.members.is_empty());
}

#[test]
fn direct_calls_have_a_temporary_seat_and_wait_for_plain_peer() {
    let (mut ui, rx) = controls();
    ui.call("dm", "Mira", "b", false);
    assert_eq!(ui.direct(), Some("dm"));
    assert!(rx.borrow().as_ref().is_some_and(|t| t.direct && !t.muted));
    ui.select(Some(1));
    assert_eq!(ui.direct(), None);
    assert_eq!(ui.rooms.len(), 2);
    assert!(!rx.borrow().as_ref().unwrap().direct);
    let mut d = Directory::new("b".into(), false);
    d.receive(&json!({"name":"VoiceParticipantChanged","data":{"channelId":"dm","sequence":1,"participants":[{"userId":"a","displayName":"A","muted":true},{"userId":"b","displayName":"B","muted":false}]}})).unwrap();
    assert!(!d.ready());
    d.receive(&json!({"name":"VoiceSignal","data":{"fromUserId":"b","kind":"state","protocolVersion":1,"payload":"{}"}})).unwrap();
    assert!(!d.ready());
    for encrypted in [false, true] {
        d.receive(&json!({"name":"VoiceSignal","data":{"fromUserId":"b","kind":"state","protocolVersion":1,"payload":json!({"encrypted":encrypted}).to_string()}})).unwrap();
        assert_eq!(d.ready(), !encrypted);
        assert_eq!(d.peer_encrypts(), encrypted);
        assert!(!d.mismatch());
    }
}

#[test]
fn encrypted_seat_requires_exact_participants_and_their_tracks() {
    let mut d = Directory::new("remote".into(), true);
    d.local_id = Some("me".into());
    let joined = json!({"name":"VoiceParticipantChanged","data":{"channelId":"dm","sequence":1,"participants":[{"userId":"me","displayName":"A","muted":true},{"userId":"remote","displayName":"B","muted":false}]}});
    let state = |encrypted| json!({"name":"VoiceSignal","data":{"fromUserId":"remote","kind":"state","protocolVersion":1,"payload":json!({"encrypted":encrypted}).to_string()}});
    let track = json!({"userId":"remote","kind":"audio","mid":"1","streamId":"voice"});
    let tracks = [track.clone()];
    d.receive(&joined).unwrap();
    assert!(d.playback(&tracks, None).is_empty());
    d.receive(&state(true)).unwrap();
    assert!(d.ready() && !d.mismatch() && d.playback(&tracks, None).contains_key("1"));
    d.receive(&state(false)).unwrap();
    assert!(!d.ready() && d.playback(&tracks, None).is_empty());
    // Only someone other than the person called is a mismatch.
    assert!(!d.mismatch());
    let mut other = state(true);
    other["data"]["fromUserId"] = json!("third");
    d.receive(&other).unwrap();
    assert!(d.mismatch());
    let mut session = sframe::fixture("me", "remote");
    session.bind(&tracks).unwrap();
    session.bind(&[]).unwrap();
    let changed = |field: &str| {
        let mut changed = track.clone();
        changed[field] = json!("other");
        [changed]
    };
    // A section goes on to another stream, and only ever of theirs.
    session.bind(&changed("streamId")).unwrap();
    assert!(session.bind(&changed("userId")).is_err());
    assert!(session.bind(&changed("kind")).is_err());
}

/// The web's `toggleCamera`: the camera is sent as soon as it opens, and until
/// then it is neither on nor to be pressed again.
#[test]
fn the_cameras_button_turns_it_on_for_everybody_and_off() {
    let (mut ui, rx) = controls();
    let asked = |rx: &Receiver| rx.borrow().as_ref().and_then(|t| t.capture.clone());
    ui.toggle_camera();
    assert!(!ui.camera() && !ui.camera_pending(), "only in a call");
    // From the moment you join, as the microphone's.
    ui.select(Some(0));
    ui.toggle_camera();
    let first = asked(&rx).unwrap();
    assert!(!first.local, "nothing of it is private");
    assert!(ui.camera_pending() && !ui.camera());
    ui.update(Update::Connected(1));
    ui.toggle_camera();
    assert!(Arc::ptr_eq(&first, &asked(&rx).unwrap()) && !first.revoked());
    // What another camera did before says nothing of this one.
    ui.update(Update::CameraOpen(1, ui.video_epoch - 1));
    assert!(ui.camera_pending());
    ui.update(Update::CameraOpen(1, ui.video_epoch));
    assert!(ui.camera() && !ui.camera_pending());
    ui.monitor(true);
    let epoch = ui.video_epoch;
    ui.update(Update::Preview(1, epoch, stage::solid(640, 360)));
    assert!(ui.preview.is_some());
    // Another device takes over the camera that is on, which goes on with
    // its picture until then, and for good when the other will not open.
    ui.choose_device(DeviceKind::Camera, Some("/dev/video7"));
    let sent = rx.borrow().clone().unwrap();
    assert_eq!(sent.routes.selected[2].as_deref(), Some("/dev/video7"));
    assert!(Arc::ptr_eq(&first, &sent.capture.unwrap()) && !first.revoked());
    assert!(ui.camera() && ui.preview.is_some());
    let changed = |became| Update::CameraChanged(1, epoch, became);
    ui.update(changed(Err(video::CAMERA_UNAVAILABLE)));
    let why = ui.problem.as_ref().map(|p| (p.kind, p.message));
    let kind = problem::Kind::Camera;
    assert_eq!(why, Some((kind, video::CAMERA_UNAVAILABLE)));
    assert!(ui.camera() && !first.revoked() && ui.preview.is_some());
    // The one that opens takes the notice away.
    ui.update(changed(Ok(())));
    assert!(ui.problem.is_none() && ui.camera());
    // Leaving the stage hides the picture and leaves the camera on.
    ui.monitor(false);
    assert!(ui.preview.is_none() && ui.camera() && !first.revoked());
    ui.toggle_camera();
    assert!(first.revoked() && asked(&rx).is_none() && !ui.camera());
    ui.update(changed(Err(video::CAMERA_UNAVAILABLE)));
    assert!(ui.problem.is_none(), "it is off already");
    // One that would not open is off again and says why.
    ui.toggle_camera();
    let late = Update::CameraOpen(1, ui.video_epoch);
    ui.update(Update::VideoError(
        1,
        ui.video_epoch,
        Source::Camera,
        video::NO_PICTURE,
    ));
    let problem = ui.problem.clone().unwrap();
    assert!(problem.kind == problem::Kind::Camera && problem.specific());
    assert!(!ui.camera_pending() && ui.current == Some(0));
    ui.update(late);
    assert!(!ui.camera());
    // It goes with the call.
    ui.toggle_camera();
    let last = asked(&rx).unwrap();
    ui.select(None);
    assert!(last.revoked() && !ui.camera_pending() && ui.source().is_none());
}

#[test]
fn receiver_level_is_bounded_and_only_for_people_in_the_current_call() {
    let (mut ui, _rx) = controls();
    let mira = Member {
        user_id: "Mira Lis".into(),
        display_name: "Mira Lis".into(),
        muted: false,
        ..Default::default()
    };
    ui.members.insert("room".into(), vec![mira]);
    assert!(!ui.set_level("Mira Lis", 150));
    ui.current = Some(0);
    assert!(!ui.set_level("Someone else", 150));
    assert!(ui.set_level("Mira Lis", 153));
    assert_eq!(ui.level("Mira Lis"), 150);
    assert!(ui.set_level("Mira Lis", 255));
    assert_eq!(ui.level("Mira Lis"), 200);
    assert!(ui.set_level("Mira Lis", 100));
    assert!(ui.people.all().is_empty());
}

#[test]
fn gate_and_suppression_are_per_person_and_reach_the_call() {
    let (mut ui, rx) = controls();
    let member = |id: &str| Member {
        user_id: id.into(),
        display_name: id.into(),
        ..Default::default()
    };
    ui.members
        .insert("room".into(), vec![member("Mira Lis"), member("Emil")]);
    assert!(!ui.set_gate("Mira Lis", true));
    ui.current = Some(0);
    assert!(!ui.set_gate("Someone else", true));
    assert!(!ui.set_suppression("Someone else", true));
    assert!(ui.set_gate("Mira Lis", true));
    assert!(ui.set_suppression("Emil", true));
    assert!(ui.set_level("Emil", 150));
    assert!(ui.gated("Mira Lis") && !ui.suppressed("Mira Lis"));
    assert!(ui.suppressed("Emil") && !ui.gated("Emil"));
    let sent = rx.borrow().clone().unwrap().people;
    assert_eq!(
        sent,
        HashMap::from([
            (
                "Mira Lis".into(),
                people::Preference {
                    gated: true,
                    ..Default::default()
                }
            ),
            (
                "Emil".into(),
                people::Preference {
                    volume: 150,
                    screen_volume: 100,
                    gated: false,
                    suppressed: true
                }
            ),
        ])
    );
    // Turning the gate off again leaves her with no preference at all.
    assert!(ui.set_gate("Mira Lis", false));
    assert!(!rx.borrow().clone().unwrap().people.contains_key("Mira Lis"));
    // A new level keeps the switches.
    ui.set_level("Emil", 125);
    assert_eq!(ui.level("Emil"), 125);
    assert!(ui.suppressed("Emil"));
}

#[test]
fn the_signed_in_account_reads_its_own_people() {
    let dir = std::env::temp_dir().join(format!("stellarr-voice-{}", uuid::Uuid::new_v4()));
    let (mut ui, _rx) = controls();
    ui.file = Some(dir.join("voice-v1.json"));
    let account = |me: &str| {
        Update::Account(Box::new(board::Account {
            me: me.into(),
            keys: Default::default(),
            arrivals: true,
            voice: None,
            sensitivity: None,
        }))
    };
    ui.update(account("ada"));
    ui.members.insert(
        "room".into(),
        vec![Member {
            user_id: "Mira Lis".into(),
            ..Default::default()
        }],
    );
    ui.current = Some(0);
    assert!(ui.set_suppression("Mira Lis", true));
    assert!(dir.join("voice-participants/ada.json").is_file());
    ui.update(account("bob"));
    assert!(!ui.suppressed("Mira Lis"));
    ui.update(account("ada"));
    assert!(ui.suppressed("Mira Lis"));
    // A detached controller keeps them in memory only.
    let (mut detached, _rx) = controls();
    detached.update(account("ada"));
    assert!(!detached.suppressed("Mira Lis"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn an_epoch_a_frame_names_is_looked_for_at_most_every_two_seconds() {
    // As the web's CallCrypto.lookUp (callCrypto.ts 253–265).
    let mut lookups = peer::Lookups::default();
    let now = Instant::now();
    let after = |ms| now + Duration::from_millis(ms);
    assert_eq!(lookups.next(vec![4, 5], now), Some(4));
    assert_eq!(lookups.next(vec![4], after(1_000)), None);
    assert_eq!(lookups.next(vec![4, 5], after(1_000)), Some(5));
    assert_eq!(lookups.next(vec![], after(1_500)), None);
    assert_eq!(lookups.next(vec![5, 4], after(2_000)), Some(4));
}

/// What the call tells next, but for its wait for the microphone.
async fn past_opening(updates: &mut mpsc::Receiver<Event>) -> Option<Event> {
    loop {
        match updates.recv().await {
            Some(Event::Voice(Update::Opening(..))) => {}
            next => return next,
        }
    }
}

// The next request the call sends the hub.
async fn request(ws: &mut tokio_tungstenite::WebSocketStream<tokio::net::TcpStream>) -> Value {
    let message = ws.next().await.unwrap().unwrap();
    serde_json::from_str(message.to_text().unwrap()).unwrap()
}

/// A room's seat up to its first offer: the clock, the seat, the session
/// `sid`, then how this side stands and the offer, which it returns.
async fn seat_with_offer(
    ws: &mut tokio_tungstenite::WebSocketStream<tokio::net::TcpStream>,
) -> [Value; 2] {
    ws.send(Message::text(r#"{"type":"ready"}"#)).await.unwrap();
    let clock = request(ws).await;
    assert_eq!(clock["method"], "GetRtcClock");
    let now = json!({"type":"result","id":1,"value":board::now_ms()});
    ws.send(Message::text(now.to_string())).await.unwrap();
    let mut last = [Value::Null, Value::Null];
    for (id, method) in [
        (2, "JoinVoice"),
        (3, "OpenMediaSession"),
        (4, "SendVoiceSignal"),
        (5, "SendMediaSignal"),
    ] {
        let req = request(ws).await;
        assert_eq!((&req["id"], &req["method"]), (&json!(id), &json!(method)));
        if id < 4 {
            let value = if id == 2 {
                json!(null)
            } else {
                json!({"sessionId":"sid"})
            };
            let result = json!({"type":"result","id":id,"value":value});
            ws.send(Message::text(result.to_string())).await.unwrap();
        }
        last = [std::mem::take(&mut last[1]), req];
    }
    last
}

/// The next session's opening on the same seat, after its pause: 200 to
/// 300 ms in tests for the web's 2 to 3 s, then twice and four times that.
/// The call names the pause it chose; the clock only shows that it waited,
/// as what a busy machine adds on top is no pause of the call's.
async fn open_on(
    ws: &mut tokio_tungstenite::WebSocketStream<tokio::net::TcpStream>,
    id: u64,
    pause: u64,
    room: &str,
) {
    let at = Instant::now();
    let req = request(ws).await;
    assert_eq!(
        (&req["id"], &req["method"], &req["args"]),
        (&json!(id), &json!("OpenMediaSession"), &json!([room]))
    );
    let waited = at.elapsed().as_millis() as u64;
    let given = peer::GIVEN_PAUSE.get().as_millis() as u64;
    assert!(
        (pause..=pause * 3 / 2).contains(&given) && waited + 10 >= given,
        "{waited}, given {given}, for {pause}"
    );
}

#[tokio::test]
async fn a_lost_media_session_is_replaced_on_the_same_seat() {
    // As the web's replacements (webrtcSfu.ts `replace`): a session the
    // server closes, an opening it refuses or a signal of the session it
    // refuses is followed by a new session on the same seat, after a pause
    // that doubles, three times in a row. Then the call says the media
    // server is lost, and keeps the seat.
    let socket = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let api = Api {
        origin: format!("http://{}", socket.local_addr().unwrap()),
        cookie: "mock=only".parse().unwrap(),
        server: "srv".into(),
        client: Default::default(),
    };
    let (mut ui, rx) = controls();
    let (events, mut updates) = mpsc::channel(10);
    let output = Output {
        events,
        wake: Box::new(|| {}),
    };
    let mail = outbox::Outbox::default();
    ui.select(Some(0));
    let (_ends, keys) = watch::channel(());
    let (requests, _asked) = mpsc::channel::<crate::e2ee::CallKeys>(1);
    let hub = async {
        let (tcp, _) = socket.accept().await.unwrap();
        let mut ws = accept_hdr_async(tcp, |_: &Request, mut resp: Response| {
            resp.headers_mut()
                .insert("sec-websocket-protocol", "stellarr.v1".parse().unwrap());
            Ok(resp)
        })
        .await
        .unwrap();
        seat_with_offer(&mut ws).await;
        let closed = |session: &str| {
            json!({"type":"event","name":"MediaSessionClosed","data":{"channelId":"room","sessionId":session,"reason":"media-server-lost"}}).to_string()
        };
        let refused = |id: u64| {
            json!({"type":"error","id":id,"error":"Media sessions open too fast."}).to_string()
        };
        ws.send(Message::text(closed("sid"))).await.unwrap();
        open_on(&mut ws, 6, 200, "room").await;
        ws.send(Message::text(refused(6))).await.unwrap();
        open_on(&mut ws, 7, 400, "room").await;
        let opened = json!({"type":"result","id":7,"value":{"sessionId":"sid2"}});
        ws.send(Message::text(opened.to_string())).await.unwrap();
        // Opened, the new connection is offered, and nothing else is said.
        let offer = request(&mut ws).await;
        assert_eq!(
            (&offer["id"], &offer["method"]),
            (&json!(8), &json!("SendMediaSignal"))
        );
        assert_eq!(offer["args"][0]["sessionId"], "sid2");
        assert_eq!(offer["args"][0]["kind"], "offer");
        // The old session's close is its own.
        ws.send(Message::text(closed("sid"))).await.unwrap();
        let quiet = timeout(Duration::from_millis(400), ws.next()).await;
        assert!(quiet.is_err(), "{quiet:?}");
        // A refused signal of this session loses it as a close would.
        ws.send(Message::text(refused(8))).await.unwrap();
        open_on(&mut ws, 9, 800, "room").await;
        // A fourth loss in a row gives up, once.
        ws.send(Message::text(refused(9))).await.unwrap();
        loop {
            match updates.recv().await {
                Some(Event::Voice(Update::MediaLost(1))) => break,
                Some(Event::Voice(Update::Failed(..))) | None => panic!("the call ended"),
                _ => {}
            }
        }
        let quiet = timeout(Duration::from_millis(1_500), ws.next()).await;
        assert!(quiet.is_err(), "{quiet:?}");
        while let Ok(update) = updates.try_recv() {
            assert!(!matches!(
                update,
                Event::Voice(Update::MediaLost(_) | Update::Failed(..))
            ));
        }
        ui.update(Update::MediaLost(1));
        assert!(
            ui.problem
                .as_ref()
                .is_some_and(|p| p.message == problem::MEDIA_LOST)
        );
        assert_eq!(ui.current, Some(0));
    };
    tokio::select! {
        _=run_calls(Arc::new(api),rx,&mail,keys,requests)=>panic!(),
        _=mail.forward(&output)=>unreachable!(),
        _=hub=>{},
        _=tokio::time::sleep(Duration::from_secs(60))=>panic!("hub timeout")
    }
}

#[tokio::test]
async fn a_plain_call_follows_its_conversation_into_encryption() {
    // As the web's call (webrtc.ts 1077–1115): the conversation switched on,
    // or the other side encrypting, makes a plain call ask for an epoch. With
    // none it stays plain; with one, a new media session carries it
    // encrypted on the same seat.
    let socket = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let api = Api {
        origin: format!("http://{}", socket.local_addr().unwrap()),
        cookie: "mock=only".parse().unwrap(),
        server: "srv".into(),
        client: Default::default(),
    };
    let (mut ui, rx) = controls();
    let (events, mut updates) = mpsc::channel(10);
    let output = Output {
        events,
        wake: Box::new(|| {}),
    };
    let mail = outbox::Outbox::default();
    ui.call("dm", "Mira", "peer", false);
    let (ends, keys) = watch::channel(());
    let (requests, mut asked) = mpsc::channel::<crate::e2ee::CallKeys>(1);
    let (told, mut questions) = mpsc::unbounded_channel();
    let answer = async {
        let mut follows = 0;
        while let Some(ask) = asked.recv().await {
            match ask {
                crate::e2ee::CallKeys::Plain(id, peer, reply) => {
                    assert_eq!((id.as_str(), peer.as_str()), ("dm", "peer"));
                    let _ = reply.send(Ok(()));
                    let _ = told.send("plain");
                }
                crate::e2ee::CallKeys::Follow(id, peer, reply) => {
                    assert_eq!((id.as_str(), peer.as_str()), ("dm", "peer"));
                    follows += 1;
                    let directory = json!({
                        "encryption": {"state": "on", "currentEpochId": "now"},
                        "currentEpoch": {"id": "now", "sequence": 3},
                    });
                    let _ = reply.send(match follows {
                        1 => Err(crate::encryption::CODE_CHANGED),
                        2 => Err(crate::e2ee::NOT_OPEN),
                        _ => Ok(Arc::new(crate::e2ee::Epoch::sample(
                            "dm", "me", "peer", directory,
                        ))),
                    });
                    let _ = told.send("follow");
                }
                _ => panic!("a plain call asks only to start and to follow"),
            }
        }
        std::future::pending::<()>().await
    };
    let hub = async {
        let (tcp, _) = socket.accept().await.unwrap();
        let mut ws = accept_hdr_async(tcp, |_: &Request, mut resp: Response| {
            resp.headers_mut()
                .insert("sec-websocket-protocol", "stellarr.v1".parse().unwrap());
            Ok(resp)
        })
        .await
        .unwrap();
        ws.send(Message::text(r#"{"type":"ready"}"#)).await.unwrap();
        assert_eq!(questions.recv().await, Some("plain"));
        for (id, method) in [
            (1, "JoinVoice"),
            (2, "OpenMediaSession"),
            (3, "SendVoiceSignal"),
            (4, "SendMediaSignal"),
        ] {
            let req = request(&mut ws).await;
            assert_eq!((&req["id"], &req["method"]), (&json!(id), &json!(method)));
            if id < 3 {
                let value = if id == 1 {
                    json!(null)
                } else {
                    json!({"sessionId":"sid"})
                };
                let result = json!({"type":"result","id":id,"value":value});
                ws.send(Message::text(result.to_string())).await.unwrap();
            }
            if id == 3 {
                let payload = req["args"][0]["payload"].as_str().unwrap();
                assert_eq!(
                    serde_json::from_str::<Value>(payload).unwrap()["encrypted"],
                    false
                );
            }
        }
        // A plain call has no keys to lose.
        ends.send_replace(());
        // Switched on, with no keys to follow with: it stays as it is.
        let on = json!({"type":"event","name":"DirectEncryptionChanged","data":{"conversationId":"dm","encryption":{"state":"on"}}});
        ws.send(Message::text(on.to_string())).await.unwrap();
        assert_eq!(questions.recv().await, Some("follow"));
        let quiet = timeout(Duration::from_millis(300), ws.next()).await;
        assert!(quiet.is_err(), "{quiet:?}");
        // The other side encrypts: asked again, it follows them, once the
        // conversation is open here.
        let encrypts = json!({"type":"event","name":"VoiceSignal","data":{"channelId":"dm","fromUserId":"peer","kind":"state","protocolVersion":1,"payload":json!({"encrypted":true}).to_string()}});
        ws.send(Message::text(encrypts.to_string())).await.unwrap();
        assert_eq!(questions.recv().await, Some("follow"));
        assert_eq!(questions.recv().await, Some("follow"));
        let mut req = request(&mut ws).await;
        while req["method"] != "OpenMediaSession" {
            assert_ne!(req["method"], "JoinVoice", "{req}");
            req = request(&mut ws).await;
        }
        assert_eq!(req["args"], json!(["dm"]));
        let result = json!({"type":"result","id":req["id"],"value":{"sessionId":"sid2"}});
        ws.send(Message::text(result.to_string())).await.unwrap();
        // The session it replaced closes unheeded.
        let closed = json!({"type":"event","name":"MediaSessionClosed","data":{"channelId":"dm","sessionId":"sid"}});
        ws.send(Message::text(closed.to_string())).await.unwrap();
        let state = request(&mut ws).await;
        assert_eq!(state["method"], "SendVoiceSignal");
        let payload = state["args"][0]["payload"].as_str().unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(payload).unwrap()["encrypted"],
            true
        );
        let offer = request(&mut ws).await;
        assert_eq!(offer["method"], "SendMediaSignal");
        assert_eq!(offer["args"][0]["sessionId"], "sid2");
        assert_eq!(offer["args"][0]["kind"], "offer");
        loop {
            match updates.recv().await {
                Some(Event::Voice(Update::Encrypted(1))) => break,
                Some(Event::Voice(Update::Failed(..))) | None => panic!("the call ended"),
                _ => {}
            }
        }
        // The call shows as encrypted.
        assert!(!ui.encrypted());
        ui.update(Update::Encrypted(1));
        assert!(ui.encrypted());
        // From now on it ends with this device's keys.
        ends.send_replace(());
        loop {
            match updates.recv().await {
                Some(Event::Voice(Update::Failed(1, reason))) => {
                    assert_eq!(reason, LOST);
                    break;
                }
                None => panic!(),
                _ => {}
            }
        }
    };
    tokio::select! {
        _=run_calls(Arc::new(api),rx,&mail,keys,requests)=>panic!(),
        _=mail.forward(&output)=>unreachable!(),
        _=answer=>panic!(),
        _=hub=>{},
        _=tokio::time::sleep(Duration::from_secs(60))=>panic!("hub timeout")
    }
}

#[tokio::test]
async fn following_into_encryption_drops_a_replacement_wait_and_opens_at_once() {
    // As the web's `renew` (webrtcSfu.ts): a plain call that follows its
    // conversation into encryption while it waits to replace a lost
    // session opens the encrypted one at once, with a fresh run of
    // replacements. That the wait it dropped opens nothing later is
    // renewal.rs's to test, on a clock of its own.
    let socket = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let api = Api {
        origin: format!("http://{}", socket.local_addr().unwrap()),
        cookie: "mock=only".parse().unwrap(),
        server: "srv".into(),
        client: Default::default(),
    };
    let (mut ui, rx) = controls();
    let (events, mut updates) = mpsc::channel(10);
    let output = Output {
        events,
        wake: Box::new(|| {}),
    };
    let mail = outbox::Outbox::default();
    ui.call("dm", "Mira", "peer", false);
    let (_ends, keys) = watch::channel(());
    let (requests, mut asked) = mpsc::channel::<crate::e2ee::CallKeys>(1);
    let answer = async {
        while let Some(ask) = asked.recv().await {
            match ask {
                crate::e2ee::CallKeys::Plain(_, _, reply) => {
                    let _ = reply.send(Ok(()));
                }
                crate::e2ee::CallKeys::Follow(id, peer, reply) => {
                    assert_eq!((id.as_str(), peer.as_str()), ("dm", "peer"));
                    let directory = json!({
                        "encryption": {"state": "on", "currentEpochId": "now"},
                        "currentEpoch": {"id": "now", "sequence": 3},
                    });
                    let epoch = crate::e2ee::Epoch::sample("dm", "me", "peer", directory);
                    let _ = reply.send(Ok(Arc::new(epoch)));
                }
                _ => panic!("a plain call asks only to start and to follow"),
            }
        }
        std::future::pending::<()>().await
    };
    let hub = async {
        let (tcp, _) = socket.accept().await.unwrap();
        // As the server does: an event sent right after another is not
        // held back until the call acknowledges the first.
        tcp.set_nodelay(true).unwrap();
        let mut ws = accept_hdr_async(tcp, |_: &Request, mut resp: Response| {
            resp.headers_mut()
                .insert("sec-websocket-protocol", "stellarr.v1".parse().unwrap());
            Ok(resp)
        })
        .await
        .unwrap();
        ws.send(Message::text(r#"{"type":"ready"}"#)).await.unwrap();
        for (id, method) in [
            (1, "JoinVoice"),
            (2, "OpenMediaSession"),
            (3, "SendVoiceSignal"),
            (4, "SendMediaSignal"),
        ] {
            let req = request(&mut ws).await;
            assert_eq!((&req["id"], &req["method"]), (&json!(id), &json!(method)));
            if id < 3 {
                let value = if id == 1 {
                    json!(null)
                } else {
                    json!({"sessionId":"sid"})
                };
                let result = json!({"type":"result","id":id,"value":value});
                ws.send(Message::text(result.to_string())).await.unwrap();
            }
        }
        // Lost: the next session waits an hour, so that it opens within this
        // test only if the wait is dropped. The conversation is switched on
        // meanwhile.
        const HOUR: Duration = Duration::from_secs(3600);
        peer::TEST_PAUSE.set(Some(HOUR));
        let closed = json!({"type":"event","name":"MediaSessionClosed","data":{"channelId":"dm","sessionId":"sid"}});
        ws.send(Message::text(closed.to_string())).await.unwrap();
        let on = json!({"type":"event","name":"DirectEncryptionChanged","data":{"conversationId":"dm","encryption":{"state":"on"}}});
        ws.send(Message::text(on.to_string())).await.unwrap();
        let open = request(&mut ws).await;
        assert_eq!(
            (&open["id"], &open["method"]),
            (&json!(5), &json!("OpenMediaSession"))
        );
        // The wait was under way when the change came.
        assert!(peer::GIVEN_PAUSE.get() >= HOUR);
        peer::TEST_PAUSE.set(None);
        let result = json!({"type":"result","id":5,"value":{"sessionId":"sid2"}});
        ws.send(Message::text(result.to_string())).await.unwrap();
        // The new session's first word says the call encrypts, and it is
        // offered.
        let state = request(&mut ws).await;
        assert_eq!(state["method"], "SendVoiceSignal");
        let payload = state["args"][0]["payload"].as_str().unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(payload).unwrap()["encrypted"],
            true
        );
        let offer = request(&mut ws).await;
        assert_eq!(
            (&offer["id"], &offer["method"]),
            (&json!(7), &json!("SendMediaSignal"))
        );
        assert_eq!(offer["args"][0]["sessionId"], "sid2");
        loop {
            match updates.recv().await {
                Some(Event::Voice(Update::Encrypted(1))) => break,
                Some(Event::Voice(Update::Failed(..) | Update::MediaLost(_))) | None => {
                    panic!("the call ended")
                }
                _ => {}
            }
        }
        // It counted as no loss: three replacements again before giving up.
        let refused = |id: u64| json!({"type":"error","id":id}).to_string();
        let closed = json!({"type":"event","name":"MediaSessionClosed","data":{"channelId":"dm","sessionId":"sid2"}});
        ws.send(Message::text(closed.to_string())).await.unwrap();
        open_on(&mut ws, 8, 200, "dm").await;
        ws.send(Message::text(refused(8))).await.unwrap();
        open_on(&mut ws, 9, 400, "dm").await;
        ws.send(Message::text(refused(9))).await.unwrap();
        open_on(&mut ws, 10, 800, "dm").await;
        ws.send(Message::text(refused(10))).await.unwrap();
        loop {
            match updates.recv().await {
                Some(Event::Voice(Update::MediaLost(1))) => break,
                Some(Event::Voice(Update::Failed(..))) | None => panic!("the call ended"),
                _ => {}
            }
        }
    };
    tokio::select! {
        _=run_calls(Arc::new(api),rx,&mail,keys,requests)=>panic!(),
        _=mail.forward(&output)=>unreachable!(),
        _=answer=>panic!(),
        _=hub=>{},
        _=tokio::time::sleep(Duration::from_secs(60))=>panic!("hub timeout")
    }
}

fn camera_wanted(showcase: &Arc<Showcase>, in_call: bool, sending: bool) -> Vec<Cameras> {
    vec![Cameras {
        showcase: showcase.clone(),
        lease: in_call.then(|| crate::chat_ops::activities::Lease::fixture("i1")),
        watching: vec![],
        sending,
    }]
}
/// The holds the call was last told of: its own camera's and an activity's.
fn camera_holds(rx: &Receiver) -> [Option<Arc<video::Permit>>; 2] {
    let target = rx.borrow();
    let target = target.as_ref().unwrap();
    let own = target.cameras.iter().find_map(|o| o.permit.clone());
    [target.capture.clone(), own]
}

// One owner has the camera at a time, whichever came first: the call's
// stands for both, and who had it before has let go by the time the call
// hears of the next.
#[test]
fn the_camera_is_opened_once_for_the_call_and_an_activity() {
    let (mut ui, rx) = controls();
    ui.select(Some(0));
    ui.update(Update::Connected(1));
    let showcase = Showcase::new(|| {});
    // The activity first, then the call's camera.
    ui.activity_cameras(camera_wanted(&showcase, true, true));
    let [None, Some(first)] = camera_holds(&rx) else {
        panic!("the activity opens it")
    };
    assert!(!first.local, "the others see it");
    ui.capture(Some(Source::Camera));
    assert!(first.revoked());
    let [Some(calls), None] = camera_holds(&rx) else {
        panic!("the call has it for both")
    };
    // One that would not open leaves the activity's as it was.
    ui.update(Update::VideoError(
        1,
        ui.video_epoch,
        Source::Camera,
        video::CAMERA_UNAVAILABLE,
    ));
    let [None, Some(again)] = camera_holds(&rx) else {
        panic!("the activity has it back")
    };
    ui.capture(Some(Source::Camera));
    assert!(calls.revoked() && again.revoked());
    let [Some(calls), None] = camera_holds(&rx) else {
        panic!("the call has it for both")
    };
    ui.update(Update::CameraOpen(1, ui.video_epoch));
    // It goes off, and the activity's with it: nothing opens it again.
    ui.stop(Source::Camera);
    assert!(calls.revoked());
    assert!(matches!(camera_holds(&rx), [None, None]));
    ui.activity_cameras(camera_wanted(&showcase, true, false));

    // The call's first, then the activity's: no second hold.
    ui.capture(Some(Source::Camera));
    ui.update(Update::CameraOpen(1, ui.video_epoch));
    ui.activity_cameras(camera_wanted(&showcase, true, true));
    let [Some(calls), None] = camera_holds(&rx) else {
        panic!("the call's stands for both")
    };
    ui.activity_cameras(camera_wanted(&showcase, true, false));
    assert!(!calls.revoked(), "the call's camera goes on");
    ui.stop(Source::Camera);
    assert!(calls.revoked());
}

// Whoever looks away from the call can end all of it at once, the camera
// that only its activity has as well.
#[test]
fn nothing_of_you_is_seen_once_it_is_ended() {
    let (mut ui, rx) = controls();
    ui.select(Some(0));
    ui.update(Update::Connected(1));
    let showcase = Showcase::new(|| {});
    // Your own activity shows you to nobody.
    ui.activity_cameras(camera_wanted(&showcase, false, true));
    assert!(!ui.seen());
    ui.activity_cameras(camera_wanted(&showcase, true, true));
    assert!(ui.seen() && !ui.camera());
    ui.capture(Some(Source::Screen));
    ui.show_nothing();
    assert!(!ui.seen() && !ui.sharing() && ui.current.is_some());
    assert!(matches!(camera_holds(&rx), [None, None]));
}

// A camera an activity has goes with the call and with the activity, and
// one that only you see is never encoded.
#[test]
fn an_activitys_camera_goes_with_the_call_and_the_activity() {
    let (mut ui, rx) = controls();
    ui.select(Some(0));
    ui.update(Update::Connected(1));
    let showcase = Showcase::new(|| {});
    ui.activity_cameras(camera_wanted(&showcase, false, true));
    let [None, Some(own)] = camera_holds(&rx) else {
        panic!("the activity opens it")
    };
    assert!(own.local, "nobody else sees it");
    // Its own window goes on without the call, on a hold of its own.
    ui.select(None);
    assert!(own.revoked());
    let next = ui.cameras[0].permit.clone();
    assert!(next.is_some_and(|p| p.local && !p.revoked()));
    assert_eq!(showcase.shot(), Shot::Waiting);
    // Another activity takes nothing over from the last.
    let other = Showcase::new(|| {});
    ui.activity_cameras(camera_wanted(&other, false, false));
    assert!(ui.cameras[0].permit.is_none());
    // One of the call has no seat once the call is gone.
    ui.select(Some(0));
    ui.activity_cameras(camera_wanted(&other, true, true));
    assert!(ui.cameras[0].permit.is_some());
    ui.select(None);
    assert!(ui.cameras[0].permit.is_none());
    assert_eq!(other.shot(), Shot::Lost);
}

// Your own activity and the call's show your camera at once. It is opened
// for the one whose others see it, and closing either leaves it to the other.
#[test]
fn two_activities_show_the_camera_that_opens_once() {
    let (mut ui, _rx) = controls();
    ui.select(Some(0));
    ui.update(Update::Connected(1));
    let (call, own) = (Showcase::new(|| {}), Showcase::new(|| {}));
    let both = |calls, yours| {
        let mut wanted = camera_wanted(&call, true, calls);
        wanted.extend(camera_wanted(&own, false, yours));
        wanted
    };
    let holds = |ui: &Controller| [0, 1].map(|i| ui.cameras[i].permit.clone());
    ui.activity_cameras(both(false, true));
    let [None, Some(alone)] = holds(&ui) else {
        panic!("your own opens it")
    };
    assert!(alone.local);
    let run = ui.cameras[1].sending().unwrap();
    own.mine(run, stage::solid(320, 240));
    ui.activity_cameras(both(true, true));
    let [Some(seen), None] = holds(&ui) else {
        panic!("the call's has it for both")
    };
    assert!(alone.revoked() && !seen.local);
    // Your own goes on with the pictures of the other, as the same time.
    assert_eq!(ui.cameras[1].sending(), Some(run));
    assert_eq!(own.shot(), Shot::Open);
    ui.activity_cameras(both(true, false));
    assert!(!seen.revoked() && own.own().is_none());
    ui.activity_cameras(both(true, true));
    // The call's closes.
    ui.activity_cameras(camera_wanted(&own, false, true));
    assert!(seen.revoked());
    let left = ui.cameras[0].permit.clone();
    assert!(left.is_some_and(|p| p.local && !p.revoked()));
    // The call's own camera stands for both, and takes both along.
    ui.activity_cameras(both(true, true));
    ui.capture(Some(Source::Camera));
    ui.update(Update::CameraOpen(1, ui.video_epoch));
    assert!(matches!(holds(&ui), [None, None]));
    ui.stop(Source::Camera);
    assert!(ui.cameras.iter().all(|o| o.sending().is_none()));
    // The device closes with the last of them, whichever that is.
    for last in [
        camera_wanted(&call, true, true),
        camera_wanted(&own, false, true),
    ] {
        ui.activity_cameras(both(true, true));
        ui.activity_cameras(last);
        let left = ui.cameras[0].permit.clone().unwrap();
        assert!(!left.revoked());
        ui.activity_cameras(vec![]);
        assert!(left.revoked() && call.own().is_none() && own.own().is_none());
    }
}

// Your camera is open for the page once it gives pictures and the others
// were offered it, and a word on an earlier time changes nothing.
#[test]
fn a_showcase_follows_only_the_camera_given_last() {
    let woken = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = woken.clone();
    let showcase = Showcase::new(move || {
        count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    });
    let (mut ui, _rx) = controls();
    ui.select(Some(0));
    ui.activity_cameras(camera_wanted(&showcase, true, true));
    let run = ui.cameras[0].sending().unwrap();
    showcase.mine(run, stage::solid(320, 240));
    assert_eq!(showcase.shot(), Shot::Waiting);
    showcase.offered(run);
    assert_eq!(showcase.shot(), Shot::Open);
    assert!(showcase.own().is_some());
    // One wake until the window looks.
    assert_eq!(woken.load(std::sync::atomic::Ordering::Relaxed), 1);
    assert!(showcase.take_change() && !showcase.take_change());
    ui.activity_cameras(camera_wanted(&showcase, true, false));
    assert!(showcase.own().is_none());
    showcase.mine(run, stage::solid(320, 240));
    showcase.lose(run);
    assert!(showcase.own().is_none() && showcase.shot() == Shot::Waiting);
    ui.activity_cameras(camera_wanted(&showcase, true, true));
    let next = ui.cameras[0].sending().unwrap();
    assert_ne!(run, next);
    showcase.lose(run);
    assert_eq!(showcase.shot(), Shot::Waiting);
    showcase.lose(next);
    assert_eq!(showcase.shot(), Shot::Lost);
}
