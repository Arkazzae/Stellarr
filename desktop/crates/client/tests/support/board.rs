//! Real account, upload, moderation and timed hub events. No media devices.
use super::*;
use futures_util::{SinkExt, StreamExt};
use stellarr_client::{
    chat_ops::{Op, ResultView, admin},
    voice::{
        board::{BARS, Edit, Request::*, Source, View},
        keys::Bindings as Keys,
    },
};
use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest};
async fn op(
    reader: &mut Reader,
    r: stellarr_client::voice::board::Request,
    check: impl Fn(&View) -> bool,
) {
    reader
        .operation(
            Op::Board(Box::new(r)),
            |v| matches!(v,ResultView::Board(b) if check(b)),
        )
        .await;
}
#[tokio::test]
#[ignore = "uses a disposable loopback account and silent WAV"]
async fn soundboard() {
    let (server, code) = server();
    let pw = format!("Qa7!{}", new_message_id());
    let origin = &server.origin;
    let response=http(origin,None).post(format!("{origin}/api/auth/register")).json(&json!({"username":"owner","displayName":"Owner","email":"owner@example.test","password":pw,"setupCode":code})).send().await.unwrap().error_for_status().unwrap();
    let mut cookie: header::HeaderValue = response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|s| s.to_str().ok()?.split(';').next())
        .find(|s| s.starts_with("stellarr-dev-session="))
        .unwrap()
        .parse()
        .unwrap();
    cookie.set_sensitive(true);
    let api = http(origin, Some(cookie.clone()));
    let reader = &mut Reader::start(&server, &pw).await;
    reader
        .operation(
            Op::Admin(admin::Request::CreateChannel("sound-test".into(), "voice")),
            |r| matches!(r, ResultView::Admin(_)),
        )
        .await;
    let mut wave=b"RIFF\x24\x7d\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\x3e\0\0\0\x7d\0\0\x02\0\x10\0data\0\x7d\0\0".to_vec();
    wave.resize(44 + 32000, 0);
    let file = server.dir.join("silent.wav");
    fs::write(&file, wave).unwrap();
    let mut edit = Edit {
        name: "Quiet".into(),
        glyph: "Q".into(),
        start_ms: 100,
        end_ms: 800,
    };
    let ids = std::cell::RefCell::new(vec![]);
    for name in ["Quiet", "Muted"] {
        edit.name = name.into();
        op(reader, Create(file.clone(), edit.clone()), |v| {
            if let View::Board(board) = v {
                *ids.borrow_mut() = board.sounds.iter().map(|s| s.id.clone()).collect();
                return board.can_play && board.can_manage;
            }
            false
        })
        .await;
    }
    let mut ids = ids.into_inner();
    assert_eq!(ids.len(), 2);
    ids.reverse();
    op(
        reader,
        Order(ids.clone()),
        |v| matches!(v,View::Board(b) if b.sounds[0].id==ids[0]),
    )
    .await;
    let id = &ids[0];
    edit.name = "Edited".into();
    edit.end_ms = 700;
    op(
        reader,
        Change(id.clone(), edit),
        |v| matches!(v,View::Board(b) if b.sounds[0].name=="Edited"),
    )
    .await;
    op(
        reader,
        Rules(true, true),
        |v| matches!(v,View::Board(b) if b.settings.rate_limited),
    )
    .await;
    op(
        reader,
        Choose(id.clone()),
        |v| matches!(v,View::Library(l) if l.selected_id.as_ref()==Some(id)),
    )
    .await;
    op(
        reader,
        Preview(id.clone(), true),
        |v| matches!(v,View::Preview(p) if p.seconds()==0.6),
    )
    .await;
    for source in [Source::Sound(id.clone()), Source::File(file.clone())] {
        reader
            .operation(Op::Waveform(source), |v| {
                matches!(v, ResultView::Waveform(w) if (w.duration - 1.).abs() < 0.01
                    && w.peaks.len() == BARS && w.pcm.seconds() == w.duration)
            })
            .await;
    }
    op(reader, Audible(false), |v| {
        matches!(v, View::Audible(false))
    })
    .await;
    op(reader, Volume(35), |v| matches!(v, View::Volume(35))).await;
    let mut keys = Keys::default();
    keys.assign(4, None).unwrap();
    op(
        reader,
        Bindings(keys.clone()),
        |v| matches!(v,View::Keys(k) if k==&keys),
    )
    .await;
    let get = |url: &str| api.get(format!("{origin}/api/{url}"));
    let settings: Value = get("me/settings")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(settings["voice"]["soundboardVolume"], 35);
    assert_eq!(
        settings["keybinds"]["bindings"]["toggleMute"]["code"],
        "KeyM"
    );
    assert_eq!(settings["keybinds"]["bindings"]["pushToTalk"], Value::Null);
    let boot: Value = get("bootstrap").send().await.unwrap().json().await.unwrap();
    let srv = boot["server"]["id"].as_str().unwrap();
    let room = &boot["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == "sound-test")
        .unwrap()["id"];
    let mut req = format!(
        "{}/hubs/app?serverId={srv}",
        origin.replace("http://", "ws://")
    )
    .into_client_request()
    .unwrap();
    let h = req.headers_mut();
    h.insert("cookie", cookie);
    h.insert("origin", origin.parse().unwrap());
    h.insert("sec-websocket-protocol", "stellarr.v1".parse().unwrap());
    h.insert("x-stellarr-client", "desktop-linux".parse().unwrap());
    h.insert(
        "x-stellarr-client-version",
        env!("CARGO_PKG_VERSION").parse().unwrap(),
    );
    tokio::time::timeout(Duration::from_secs(8), async {
        let (mut ws, _) = tokio_tungstenite::connect_async(req).await.unwrap();
        let mut joined = false;
        let mut played = false;
        for (i, (method, args)) in [
            ("GetRtcClock", json!([])),
            ("JoinVoice", json!([room])),
            ("PlaySoundboard", json!([room, id])),
            ("PlaySoundboard", json!([room, id])),
        ]
        .into_iter()
        .enumerate()
        {
            ws.send(Message::text(
                json!({"type":"call","id":i+1,"method":method,"args":args}).to_string(),
            ))
            .await
            .unwrap();
            loop {
                let msg = ws.next().await.unwrap().unwrap();
                let f: Value = serde_json::from_str(msg.to_text().unwrap()).unwrap();
                if matches!(
                    f["name"].as_str(),
                    Some("SoundboardPlayed" | "JoinSoundPlayed")
                ) {
                    assert_eq!(f["data"]["sound"]["id"], *id);
                    assert_eq!(f["data"]["channelId"], *room);
                    assert!(f["data"]["startsAtUnixMs"].is_i64());
                    joined |= f["name"] == "JoinSoundPlayed";
                    played |= f["name"] == "SoundboardPlayed";
                }
                if f["id"] == i + 1 {
                    assert_eq!(f["type"], if i == 3 { "error" } else { "result" });
                    if i == 0 {
                        assert!(f["value"].is_i64())
                    }
                    break;
                }
            }
        }
        assert!(joined && played);
    })
    .await
    .unwrap();
    op(
        reader,
        Choose(String::new()),
        |v| matches!(v,View::Library(l) if l.selected_id.is_none()),
    )
    .await;
    for id in ids {
        op(
            reader,
            Remove(id.clone()),
            |v| matches!(v,View::Board(b) if !b.sounds.iter().any(|s|s.id==id)),
        )
        .await
    }
}
