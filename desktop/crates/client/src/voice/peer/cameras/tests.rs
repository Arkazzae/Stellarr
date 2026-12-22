use super::*;
use crate::voice::cameras;

fn cameras_of(place: &str) -> Cameras {
    let ip = "127.0.0.1".parse().unwrap();
    let api = Api {
        origin: "http://127.0.0.1:9".into(),
        cookie: "mock=only".parse().unwrap(),
        server: "srv".into(),
        client: Default::default(),
    };
    let site = Site {
        api,
        ip,
        hub: ip,
        clock: Instant::now(),
    };
    Cameras::new(site, place.into())
}
fn order(showcase: &Arc<Showcase>, lease: Option<&str>, watching: &[&str]) -> Order {
    Order::watching(cameras::Cameras {
        showcase: showcase.clone(),
        lease: lease.map(Lease::fixture),
        watching: watching.iter().map(|user| (*user).to_owned()).collect(),
        sending: false,
    })
}
async fn call(cameras: &mut Cameras, id: u64) -> Call {
    let call = timeout(Duration::from_secs(5), cameras.next_call()).await;
    let call = call.expect("a call");
    cameras.sent(id, call.of.clone());
    call
}
fn granted(id: u64, grant: &str) -> Value {
    json!({"type":"result","id":id,"value":{"value":{"grant":grant,"sessionId":"s1","channelId":"r1"}}})
}
async fn quiet(cameras: &mut Cameras) {
    let call = timeout(Duration::from_millis(100), cameras.next_call()).await;
    assert!(call.is_err(), "{call:?}");
}

// Your own activity shows only you: nothing of it goes to the server.
#[tokio::test]
async fn your_own_activity_opens_no_room() {
    let mut c = cameras_of("c1");
    c.order(&[order(&Showcase::new(|| {}), None, &["u2"])]);
    quiet(&mut c).await;
}

// The room is asked for by the seat in the activity, in the call's channel,
// and given back once the activity goes.
#[tokio::test]
async fn a_room_is_asked_for_by_the_seat_and_given_back() {
    let mut c = cameras_of("c1");
    let showcase = Showcase::new(|| {});
    // A page with no place for anyone needs none.
    c.order(&[order(&showcase, Some("i1"), &[])]);
    quiet(&mut c).await;
    c.order(&[order(&showcase, Some("i1"), &["u2"])]);
    let open = call(&mut c, 7).await;
    assert_eq!(open.method, "ActivityCamera");
    assert_eq!(
        open.args,
        json!(["c1", {"install":"i1","access":"fixture","action":{"op":"open"}}])
    );
    c.answer(&granted(7, "g1"));
    let offer = call(&mut c, 8).await;
    assert_eq!(offer.method, "SendMediaSignal");
    let sent = &offer.args[0];
    assert_eq!(
        (&sent["channelId"], &sent["sessionId"], &sent["kind"]),
        (&json!("r1"), &json!("s1"), &json!("offer"))
    );
    c.order(&[]);
    let close = call(&mut c, 9).await;
    assert_eq!(close.args[1]["action"], json!({"op":"close","grant":"g1"}));
    quiet(&mut c).await;
}

// A room given after the activity went is given back at once, and one
// given to an activity that changed meanwhile never reaches the next.
#[tokio::test]
async fn a_room_that_comes_too_late_is_given_back() {
    let mut c = cameras_of("c1");
    let showcase = Showcase::new(|| {});
    c.order(&[order(&showcase, Some("i1"), &["u2"])]);
    call(&mut c, 1).await;
    c.order(&[order(&showcase, Some("i2"), &["u2"])]);
    let next = call(&mut c, 2).await;
    assert_eq!(next.args[1]["install"], "i2");
    c.answer(&granted(1, "late"));
    let close = call(&mut c, 3).await;
    assert_eq!(
        close.args[1],
        json!({"install":"i1","access":"fixture","action":{"op":"close","grant":"late"}})
    );
    c.answer(&granted(2, "g2"));
    assert_eq!(call(&mut c, 4).await.method, "SendMediaSignal");
}

// The room's session failing is no failure of the call: a refusal and a
// close by the server both end only that session.
#[tokio::test]
async fn a_refused_or_closed_session_is_given_back_and_tried_again() {
    let mut c = cameras_of("c1");
    c.order(&[order(&Showcase::new(|| {}), Some("i1"), &["u2"])]);
    call(&mut c, 1).await;
    // Refused by the hub, in both ways it refuses.
    c.answer(&json!({"type":"result","id":1,"value":{"error":"no","status":503}}));
    call(&mut c, 2).await;
    c.answer(&json!({"type":"error","id":2,"error":"no"}));
    call(&mut c, 3).await;
    c.answer(&granted(3, "g3"));
    call(&mut c, 4).await;
    // Another session closing says nothing of this one.
    let closed = |id: &str| json!({"type":"event","name":"MediaSessionClosed","data":{"channelId":"r1","sessionId":id}});
    c.event(&closed("other"));
    quiet(&mut c).await;
    c.event(&closed("s1"));
    let close = call(&mut c, 5).await;
    assert_eq!(close.args[1]["action"]["grant"], "g3");
    let open = call(&mut c, 6).await;
    assert_eq!(open.args[1]["action"]["op"], "open");
}

// Your camera shows in both activities, whichever of them opened it, and
// only what the call's has goes to its room.
#[tokio::test]
async fn both_activities_get_the_picture_and_the_room_only_the_calls() {
    let mut c = cameras_of("c1");
    let (call, own) = (Showcase::new(|| {}), Showcase::new(|| {}));
    let shows = |showcase, lease, sending| {
        let mut order = order(showcase, lease, &["u2"]);
        order.want.sending = sending;
        order
    };
    let picture = crate::voice::stage::solid(320, 240);
    c.order(&[shows(&call, Some("i1"), false), shows(&own, None, true)]);
    c.picture(&picture);
    assert!(call.own().is_none() && own.own().is_some());
    assert!(c.shares() && !c.relays());
    c.order(&[shows(&call, Some("i1"), true), shows(&own, None, true)]);
    c.picture(&picture);
    assert!(call.own().is_some() && c.relays());
}

// While the uplink holds the camera's main layer back, the room gets the
// thumb. Each starts there on a whole picture.
#[tokio::test]
async fn the_room_gets_the_layer_the_call_sends() {
    use video::Layer::{Main, Thumb};
    let mut c = cameras_of("c1");
    c.order(&[Order::watching(cameras::Cameras {
        showcase: Showcase::new(|| {}),
        lease: Some(Lease::fixture("i1")),
        watching: vec![],
        sending: true,
    })]);
    let (words, mut room) = unbounded_channel();
    c.room.as_mut().unwrap().words = words;
    let mut gets = |c: &mut Cameras, layer, keyframe| {
        c.packet(&video::Encoded {
            layer,
            keyframe,
            ..video::Encoded::main(str0m::format::Codec::Vp8, vec![], 0)
        });
        room.try_recv().is_ok()
    };
    assert!(gets(&mut c, Main, false) && !gets(&mut c, Thumb, true));
    for (layer, other) in [(Thumb, Main), (Main, Thumb)] {
        c.follow(layer == Main);
        assert_eq!(c.key_wanted(), Some(layer));
        assert_eq!(c.key_wanted(), None);
        assert!(!gets(&mut c, layer, false) && !gets(&mut c, other, true));
        assert!(gets(&mut c, layer, true) && gets(&mut c, layer, false));
    }
}
