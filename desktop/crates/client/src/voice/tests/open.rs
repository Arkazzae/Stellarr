//! The microphone a call begins with, against a hub on loopback.
use super::{
    reseat::{against, answer, away, no_keys, quiet, repaired, room, say, settled},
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

#[tokio::test]
async fn without_a_microphone_a_call_takes_no_seat_and_says_why() {
    use problem::Kind;
    type Joins = fn(&mut Controller);
    for join in [room as Joins, dial] {
        for (why, said) in [(Failure::Unavailable, DEVICE), (Failure::Denied, DENIED)] {
            let start = |ui: &mut Controller| {
                lacks(Some(why));
                join(ui)
            };
            against(start, no_keys, |mut call, _ends, _| async move {
                let direct = call.ui.direct().is_some();
                let mut ws = call.greet().await;
                say(&mut ws, json!({"type":"ready"})).await;
                assert!(!matches!(ws.next().await, Some(Ok(Message::Text(_)))));
                assert_eq!(call.ended().await, said);
                call.stays_away().await;
                call.ui.update(Update::Failed(1, said));
                let problem = call.ui.problem.clone().unwrap();
                assert!(problem.kind == Kind::Mic && problem.seat.is_some());
                assert_eq!(problem.denied(), why == Failure::Denied);
                assert!(call.ui.current.is_none() && call.ui.lost().is_some());
                // Tried again once there is one, it is the same call.
                lacks(None);
                call.ui.rejoin();
                let mut ws = call.greet().await;
                say(&mut ws, json!({"type":"ready"})).await;
                if !direct {
                    answer(&mut ws, "GetRtcClock", json!(board::now_ms())).await;
                }
                let seat = answer(&mut ws, "JoinVoice", Value::Null).await;
                assert_eq!(seat, if direct { "dm" } else { "room" });
                assert_eq!((opened(), held()), (1, 1));
            })
            .await
        }
    }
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
        let gone = |u: &Update| {
            matches!(
                u,
                Update::Device(1, DeviceKind::Microphone, Fallback::Unavailable)
            )
        };
        call.until(gone).await;
        assert_eq!(held(), 0);
        // A new connection to the hub takes the seat again without one.
        drop(ws);
        call.until(away(true)).await;
        let mut ws = call.greet().await;
        say(&mut ws, json!({"type":"ready"})).await;
        answer(&mut ws, "GetRtcClock", json!(board::now_ms())).await;
        assert_eq!(answer(&mut ws, "JoinVoice", Value::Null).await, "room");
        assert_eq!(settled(&mut ws, "room").await["muted"], false);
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
        let state = answer(&mut ws, "SendVoiceSignal", Value::Null).await;
        assert!(
            state["payload"]
                .as_str()
                .unwrap()
                .contains(r#""muted":false"#)
        );
        let end = Instant::now() + Duration::from_secs(5);
        while held() == 0 {
            assert!(Instant::now() < end);
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
}
