//! The microphone a call begins with, against a hub on loopback.
use super::{
    reseat::{Ws, against, answer, away, no_keys, quiet, repaired, room, say, settled},
    *,
};
use audio::stand_in::{self, held, lacks, opened};
use media::route::Failure;

fn dial(ui: &mut Controller) {
    ui.call("dm", "Mira", "peer", false)
}

#[tokio::test]
async fn the_microphone_opens_before_the_seat_and_goes_nowhere_without_one() {
    against(room, no_keys, |mut call, _ends, _| async move {
        // Not for a hub that has yet to greet the call.
        let mut ws = call.greet().await;
        quiet(&mut ws).await;
        assert_eq!(opened(), 0);
        say(&mut ws, json!({"type":"ready"})).await;
        answer(&mut ws, "GetRtcClock", json!(board::now_ms())).await;
        let join = request(&mut ws).await;
        assert_eq!((&join["method"], held()), (&json!("JoinVoice"), 1));
        // Spoken into while the seat is not given, it asks for nothing more
        // and names no address its sound could go to.
        stand_in::say(&audio::room_then_voice(40, 10));
        quiet(&mut ws).await;
        let full = json!({"type":"error","id":join["id"],"code":"refused","message":"Voice room is full."});
        say(&mut ws, full).await;
        // Refused the seat, the call closes it again.
        assert_eq!(call.ended().await, CONNECT);
        assert_eq!((opened(), held()), (1, 0));
    })
    .await
}

/// Gives a call that begins its seat, and returns how it says it stands.
async fn seated(ws: &mut Ws, direct: bool) -> Value {
    say(ws, json!({"type":"ready"})).await;
    if !direct {
        answer(ws, "GetRtcClock", json!(board::now_ms())).await;
    }
    let seat = answer(ws, "JoinVoice", Value::Null).await;
    assert_eq!(seat, if direct { "dm" } else { "room" });
    let session = json!({"sessionId":"sid"});
    answer(ws, "OpenMediaSession", session).await;
    let state = stands(ws).await;
    let offer = answer(ws, "SendMediaSignal", Value::Null).await;
    assert_eq!(offer["kind"], "offer");
    state
}
async fn stands(ws: &mut Ws) -> Value {
    let state = answer(ws, "SendVoiceSignal", Value::Null).await;
    serde_json::from_str(state["payload"].as_str().unwrap()).unwrap()
}
fn microphone(change: Fallback) -> impl Fn(&Update) -> bool {
    move |u| matches!(u, Update::Device(1, DeviceKind::Microphone, now) if *now == change)
}

/// None plugged in, one the system keeps to itself, and one that is asked for
/// and not answered, as while the system asks the person.
#[tokio::test]
async fn without_a_microphone_a_call_takes_its_seat_and_is_heard_once_there_is_one() {
    type Joins = fn(&mut Controller);
    for join in [room as Joins, dial] {
        for (why, told) in [
            (Failure::Unavailable, Fallback::Unavailable),
            (Failure::Denied, Fallback::Denied),
            (Failure::Late, Fallback::Late),
        ] {
            let start = |ui: &mut Controller| {
                lacks(Some(why));
                join(ui)
            };
            against(start, no_keys, |mut call, _ends, _| async move {
                let direct = call.ui.direct().is_some();
                let mut ws = call.greet().await;
                // The others are told that nobody is heard here.
                assert_eq!(seated(&mut ws, direct).await["muted"], true);
                call.until(microphone(told)).await;
                let problem = call.ui.problem.clone().unwrap();
                assert!(problem.lacking() && problem.seat.is_none(), "{why:?}");
                assert_eq!(problem.denied(), why == Failure::Denied);
                assert!(call.ui.current.is_some() && !call.ui.muted && call.ui.silent());
                // Plugged in, allowed or answered, it is this call's, and only
                // then do the others hear that somebody speaks.
                lacks(None);
                assert_eq!(stands(&mut ws).await["muted"], false);
                assert_eq!((opened(), held()), (1, 1));
                call.until(microphone(Fallback::Back)).await;
                assert!(call.ui.problem.is_none() && !call.ui.silent());
            })
            .await
        }
    }
}

#[tokio::test]
async fn a_microphone_plugged_in_opens_for_nobody_who_is_muted() {
    let start = |ui: &mut Controller| {
        lacks(Some(Failure::Unavailable));
        room(ui)
    };
    against(start, no_keys, |mut call, _ends, _| async move {
        let mut ws = call.greet().await;
        assert_eq!(seated(&mut ws, false).await["muted"], true);
        call.until(microphone(Fallback::Unavailable)).await;
        call.ui.mute();
        assert!(call.ui.problem.is_none());
        // A session's first change also says which pictures it wants.
        let wants = answer(&mut ws, "SendMediaSignal", Value::Null).await;
        assert_eq!(wants["kind"], "subscriptions");
        assert_eq!(stands(&mut ws).await["muted"], true);
        lacks(None);
        // Longer than the call waits before it tries again by itself.
        let next = timeout(Duration::from_millis(1_500), ws.next()).await;
        assert!(next.is_err(), "{next:?}");
        assert_eq!(opened(), 0);
        call.ui.mute();
        assert_eq!(stands(&mut ws).await["muted"], false);
        assert_eq!(held(), 1);
    })
    .await
}

#[tokio::test]
async fn a_microphone_lost_in_a_call_costs_no_seat_however_it_is_repaired() {
    against(room, no_keys, |mut call, _ends, _| async move {
        let mut ws = call.greet().await;
        seat_with_offer(&mut ws).await;
        call.ui.update(Update::Connected(1));
        // Muted and unmuted, it finds no microphone any more: that is told.
        lacks(Some(Failure::Unavailable));
        call.ui.mute();
        call.ui.mute();
        call.until(microphone(Fallback::Unavailable)).await;
        assert_eq!(held(), 0);
        // A new connection to the hub takes the seat again without one.
        drop(ws);
        call.until(away(true)).await;
        let mut ws = call.greet().await;
        say(&mut ws, json!({"type":"ready"})).await;
        answer(&mut ws, "GetRtcClock", json!(board::now_ms())).await;
        assert_eq!(answer(&mut ws, "JoinVoice", Value::Null).await, "room");
        assert_eq!(settled(&mut ws, "room").await["muted"], true);
        call.until(away(false)).await;
        // So does the notice's Reconnect, which leaves the mute alone too.
        call.ui.mute();
        call.ui.update(Update::MediaLost(1));
        call.ui.rejoin();
        let state = repaired(&mut ws).await;
        assert_eq!(
            (&state["muted"], &state["encrypted"]),
            (&json!(true), &json!(false))
        );
        assert!(call.ui.muted && call.ui.current == Some(0) && held() == 0);
        // Plugged in again, it opens for whoever unmutes.
        lacks(None);
        call.ui.mute();
        assert_eq!(stands(&mut ws).await["muted"], false);
        assert_eq!(held(), 1);
    })
    .await
}
