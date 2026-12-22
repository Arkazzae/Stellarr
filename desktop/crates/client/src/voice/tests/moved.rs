//! A moderator moves the seat to another room, and the call follows it there
//! as the web's `followMove` (webrtc.ts), against a hub on loopback.
use super::{
    reseat::{Ws, against, answer, away, no_keys, quiet, room, say, settled},
    *,
};
use crate::{chat_ops::activities::Lease, voice::cameras::Showcase};

fn moved(from: &str, to: &str) -> Value {
    let data = json!({"fromChannelId":from,"toChannelId":to});
    json!({"type":"event","name":"VoiceChannelMoved","data":data})
}
fn refused(id: &Value) -> Value {
    json!({"type":"error","id":id,"code":"refused","message":"Voice room is full."})
}
/// Takes the word of a move into a room of the list, or beside it.
fn goes(to: &'static str) -> impl Fn(&Update) -> bool {
    move |update| matches!(update, Update::Moved(1, room) if room == to)
}
/// The hub's side of a move the call follows: the seat is confirmed on the
/// connection there is, and how this side stands comes ahead of the session.
async fn followed(ws: &mut Ws, to: &str) -> Value {
    assert_eq!(answer(ws, "JoinVoice", Value::Null).await, to);
    stands(ws, to).await
}
/// How this side says it stands in the room, then its session there. What the
/// window makes of the move is said when it comes, be it in between.
async fn stands(ws: &mut Ws, room: &str) -> Value {
    let (mut state, mut sessions) = (Value::Null, 0);
    loop {
        let req = request(ws).await;
        let said = &req["args"][0];
        let opens = req["method"] == "OpenMediaSession";
        let value = opens.then(|| json!({"sessionId":"sid2"}));
        say(ws, json!({"type":"result","id":req["id"],"value":value})).await;
        match req["method"].as_str().unwrap() {
            "SendVoiceSignal" => {
                assert_eq!(
                    (&said["kind"], &said["channelId"]),
                    (&json!("state"), &json!(room))
                );
                state = serde_json::from_str(said["payload"].as_str().unwrap()).unwrap();
            }
            "OpenMediaSession" => {
                assert!(said == room && !state.is_null());
                sessions += 1;
            }
            "SendMediaSignal" => {
                assert_eq!((&said["sessionId"], sessions), (&json!("sid2"), 1));
                if said["kind"] == "offer" {
                    return state;
                }
            }
            other => panic!("{other}"),
        }
    }
}

#[tokio::test]
async fn a_move_is_followed_on_the_same_connection_with_the_microphone_open() {
    against(room, no_keys, |mut call, _ends, _| async move {
        let mut ws = call.greet().await;
        seat_with_offer(&mut ws).await;
        call.ui.update(Update::Connected(1));
        call.ui.mute();
        while request(&mut ws).await["method"] != "SendVoiceSignal" {}
        let opened = audio::stand_in::opened();
        // Another room's news, and a move to where the call is already.
        say(&mut ws, moved("other", "third")).await;
        say(&mut ws, moved("room", "room")).await;
        quiet(&mut ws).await;
        say(&mut ws, moved("room", "other")).await;
        call.until(goes("other")).await;
        assert_eq!(call.ui.current, Some(1));
        assert!(!call.ui.connected && call.ui.muted);
        let join = request(&mut ws).await;
        assert_eq!(
            (&join["method"], &join["args"]),
            (&json!("JoinVoice"), &json!(["other"]))
        );
        // What was still to be answered about the last room says nothing of
        // this one, and nothing is asked before the seat is confirmed.
        say(&mut ws, refused(&json!(4))).await;
        say(&mut ws, refused(&json!(5))).await;
        quiet(&mut ws).await;
        say(
            &mut ws,
            json!({"type":"result","id":join["id"],"value":null}),
        )
        .await;
        assert_eq!(stands(&mut ws, "other").await["muted"], true);
        assert!(call.ui.problem.is_none());
        assert_eq!(audio::stand_in::opened(), opened);
        // A connection lost there comes back to the room moved to.
        drop(ws);
        call.until(away(true)).await;
        let mut ws = call.greet().await;
        say(&mut ws, json!({"type":"ready"})).await;
        answer(&mut ws, "GetRtcClock", json!(board::now_ms())).await;
        assert_eq!(answer(&mut ws, "JoinVoice", Value::Null).await, "other");
        settled(&mut ws, "other").await;
        call.until(away(false)).await;
    })
    .await
}

#[tokio::test]
async fn a_move_that_cannot_be_followed_ends_the_call() {
    // The room refuses, or the connection goes before it answers.
    for refuses in [true, false] {
        against(room, no_keys, |mut call, _ends, _| async move {
            let mut ws = call.greet().await;
            seat_with_offer(&mut ws).await;
            say(&mut ws, moved("room", "other")).await;
            let join = request(&mut ws).await;
            assert_eq!(join["method"], "JoinVoice");
            if refuses {
                say(&mut ws, refused(&join["id"])).await;
            } else {
                drop(ws);
            }
            assert_eq!(call.ended().await, UNFOLLOWED);
            assert_eq!(audio::stand_in::held(), 0);
            // As one the server ended: you are out, with your leave's sound,
            // and no room is offered back.
            call.ui.update(Update::Failed(1, UNFOLLOWED));
            assert!(call.ui.current.is_none() && call.ui.lost().is_none());
            assert!(call.ui.problem.as_ref().unwrap().seat.is_none());
            call.stays_away().await;
        })
        .await
    }
}

#[tokio::test]
async fn a_second_move_is_followed_in_place_of_the_first() {
    against(room, no_keys, |mut call, _ends, _| async move {
        let mut ws = call.greet().await;
        seat_with_offer(&mut ws).await;
        say(&mut ws, moved("room", "other")).await;
        let first = request(&mut ws).await;
        // A room no list of rooms has yet.
        say(&mut ws, moved("other", "attic")).await;
        call.until(goes("attic")).await;
        let place = &call.ui.rooms[call.ui.current.unwrap()];
        assert_eq!((place.id.as_str(), place.name.as_str()), ("attic", ""));
        // The first one's answer decides nothing any more.
        say(&mut ws, refused(&first["id"])).await;
        followed(&mut ws, "attic").await;
    })
    .await
}

#[tokio::test]
async fn a_move_before_the_call_is_up_is_followed_too() {
    // Word of it comes ahead of the seat's answer, or of the session's.
    for early in [true, false] {
        against(room, no_keys, |mut call, _ends, _| async move {
            let mut ws = call.greet().await;
            say(&mut ws, json!({"type":"ready"})).await;
            answer(&mut ws, "GetRtcClock", json!(board::now_ms())).await;
            let mut asked = request(&mut ws).await;
            if !early {
                say(
                    &mut ws,
                    json!({"type":"result","id":asked["id"],"value":null}),
                )
                .await;
                asked = request(&mut ws).await;
                assert_eq!(asked["method"], "OpenMediaSession");
            }
            say(&mut ws, moved("room", "other")).await;
            let answer = if early {
                json!({"type":"result","id":asked["id"],"value":null})
            } else {
                refused(&asked["id"])
            };
            say(&mut ws, answer).await;
            assert_eq!(
                super::reseat::answer(&mut ws, "JoinVoice", Value::Null).await,
                "other"
            );
            let sid = json!({"sessionId":"sid"});
            assert_eq!(
                super::reseat::answer(&mut ws, "OpenMediaSession", sid).await,
                "other"
            );
            let state = super::reseat::answer(&mut ws, "SendVoiceSignal", Value::Null).await;
            assert_eq!(state["channelId"], "other");
            call.until(goes("other")).await;
            assert_eq!(call.ui.current, Some(1));
        })
        .await
    }
}

#[tokio::test]
async fn a_move_heard_on_the_way_back_is_followed() {
    against(room, no_keys, |mut call, _ends, _| async move {
        let mut ws = call.greet().await;
        seat_with_offer(&mut ws).await;
        drop(ws);
        call.until(away(true)).await;
        let mut ws = call.greet().await;
        say(&mut ws, json!({"type":"ready"})).await;
        answer(&mut ws, "GetRtcClock", json!(board::now_ms())).await;
        let join = request(&mut ws).await;
        say(&mut ws, moved("room", "other")).await;
        say(
            &mut ws,
            json!({"type":"result","id":join["id"],"value":null}),
        )
        .await;
        call.until(goes("other")).await;
        assert!(!call.ui.reconnecting() && call.ui.current == Some(1));
        followed(&mut ws, "other").await;
    })
    .await
}

#[tokio::test]
async fn a_private_call_is_never_moved() {
    let dial = |ui: &mut Controller| ui.call("dm", "Mira", "peer", false);
    against(dial, no_keys, |call, _ends, _| async move {
        let mut ws = call.greet().await;
        say(&mut ws, json!({"type":"ready"})).await;
        answer(&mut ws, "JoinVoice", Value::Null).await;
        answer(&mut ws, "OpenMediaSession", json!({"sessionId":"sid"})).await;
        answer(&mut ws, "SendVoiceSignal", Value::Null).await;
        answer(&mut ws, "SendMediaSignal", Value::Null).await;
        say(&mut ws, moved("dm", "other")).await;
        quiet(&mut ws).await;
        assert_eq!(call.ui.direct(), Some("dm"));
    })
    .await
}

#[test]
fn the_controller_takes_everything_of_yours_along() {
    let (mut ui, rx) = controls();
    ui.me = "me".into();
    let screen = Track {
        user: "mira".into(),
        stream: "screen".into(),
        source: Source::Screen,
        mid: "1".into(),
    };
    let list = |room: &str, sequence, people: &[&str]| {
        let seated = |id: &&str| Member {
            user_id: id.to_string(),
            ..Default::default()
        };
        Update::Roster(Roster {
            channel_id: room.into(),
            sequence,
            participants: people.iter().map(seated).collect(),
        })
    };
    ui.select(Some(0));
    ui.update(Update::Connected(1));
    ui.update(list("room", 1, &["me", "mira"]));
    ui.open_stage("me");
    ui.mute();
    ui.deafen();
    ui.set_level("mira", 60);
    ui.capture(Some(Source::Camera));
    ui.capture(Some(Source::Screen));
    ui.update(Update::Sources(1, vec![screen.clone()]));
    let theirs = ui.tiles().iter().position(|t| t.screen && t.user == "mira");
    ui.focus_tile(theirs.unwrap());
    let ask = |lease| cameras::Cameras {
        showcase: Showcase::new(|| {}),
        lease,
        watching: vec![],
        sending: true,
    };
    ui.activity_cameras(vec![ask(Some(Lease::fixture("games"))), ask(None)]);
    ui.update(Update::Unsteady(1, true));
    ui.update(Update::MediaLost(1));
    let permits = |rx: &Receiver| {
        let now = rx.borrow().clone().unwrap();
        (now.capture.unwrap(), now.sharing.unwrap())
    };
    let before = permits(&rx);

    // Another call's word changes nothing.
    ui.update(Update::Moved(0, "other".into()));
    assert_eq!(ui.current, Some(0));
    ui.update(Update::Moved(1, "other".into()));

    let now = rx.borrow().clone().unwrap();
    assert_eq!(
        (ui.current, now.id.as_str(), now.generation),
        (Some(1), "other", 1)
    );
    assert!(now.muted && now.deaf && now.people["mira"].volume == 60);
    let after = permits(&rx);
    assert!(Arc::ptr_eq(&before.0, &after.0) && !after.0.revoked());
    assert!(Arc::ptr_eq(&before.1, &after.1) && !after.1.revoked());
    // The room's own is gone, and what was wrong in it.
    assert!(!ui.connected && !ui.unsteady() && !ui.media_lost() && ui.problem.is_none());
    assert!(ui.sources.is_empty() && ui.watching().is_none() && ui.focused().is_none());
    assert_eq!(ui.tiles().iter().filter(|t| t.user == "mira").count(), 0);
    // The activity stays behind, and your own has the camera from the call.
    assert!(ui.cameras.len() == 1 && ui.cameras[0].want.lease.is_none());
    // Moved after you, the screen you watched goes on playing.
    ui.update(Update::Connected(1));
    ui.update(list("other", 1, &["me", "mira"]));
    let there = Track {
        mid: "7".into(),
        ..screen
    };
    ui.update(Update::Sources(1, vec![there.clone()]));
    assert!(ui.watching() == Some(&there) && ui.listening());
    // One you put away does not come back by itself.
    ui.stop_watching();
    ui.update(Update::Moved(1, "room".into()));
    ui.update(Update::Sources(1, vec![there]));
    assert!(ui.watching().is_none());
}
