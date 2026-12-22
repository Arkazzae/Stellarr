//! What is asked of a call before it is up, against a hub on loopback.
use super::{
    reseat::{against, answer, no_keys, quiet, room, say},
    *,
};
use board::{Board, Rules, Sound};

fn board() -> Board {
    Board {
        can_play: true,
        can_manage: false,
        settings: Rules {
            everyone_can_play: true,
            rate_limited: true,
        },
        sounds: vec![Sound {
            id: "gong".into(),
            name: "Gong".into(),
            glyph: "🔔".into(),
            url: "/assets/a".into(),
            duration_seconds: 2.,
            trim_start_seconds: 0.,
            trim_end_seconds: 1.,
        }],
    }
}

/// The hub refuses the web a sound for a room it has no seat in yet, and the
/// pads are free again at once. With the seat it plays, though the media
/// server has yet to answer.
#[tokio::test]
async fn a_sound_asked_for_before_the_seat_is_refused_and_after_it_plays() {
    against(room, no_keys, |mut call, _ends, _| async move {
        let mut ws = call.greet().await;
        say(&mut ws, json!({"type":"ready"})).await;
        answer(&mut ws, "GetRtcClock", json!(board::now_ms())).await;
        let join = request(&mut ws).await;
        assert_eq!(join["method"], "JoinVoice");
        call.ui.board_play("gong", &board()).unwrap();
        assert!(call.ui.board_cooldown() > 0);
        assert!(call.ui.board_play("gong", &board()).is_err());
        quiet(&mut ws).await;
        let seated = json!({"type":"result","id":join["id"],"value":null});
        say(&mut ws, seated).await;
        call.until(|u| matches!(u, Update::BoardError(1))).await;
        assert_eq!(call.ui.board_cooldown(), 0);
        let open = request(&mut ws).await;
        assert_eq!(open["method"], "OpenMediaSession");
        call.ui.board_play("gong", &board()).unwrap();
        let opened = json!({"type":"result","id":open["id"],"value":{"sessionId":"sid"}});
        say(&mut ws, opened).await;
        let played = loop {
            let next = request(&mut ws).await;
            if next["method"] == "PlaySoundboard" {
                break next;
            }
        };
        assert_eq!(played["args"], json!(["room", "gong"]));
        assert!(!call.ui.connected);
    })
    .await
}
