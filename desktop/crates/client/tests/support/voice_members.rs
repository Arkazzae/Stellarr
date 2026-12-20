//! Exercise real hub seats and moderation without opening an audio device.
use super::*;
use futures_util::{SinkExt, StreamExt};
use stellarr_client::chat_ops::{
    Op, ResultView,
    admin::{
        Panel, Request,
        voice_members::{Change, Roster},
    },
};
use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest};

pub(super) async fn exercise(
    reader: &mut Reader,
    origin: &str,
    guest: &Http,
    cookie: header::HeaderValue,
) {
    tokio::time::timeout(
        Duration::from_secs(15),
        moderate(reader, origin, guest, cookie),
    )
    .await
    .expect("voice moderation timed out")
}

async fn moderate(reader: &mut Reader, origin: &str, guest: &Http, cookie: header::HeaderValue) {
    for name in ["west", "east"] {
        reader
            .operation(
                Op::Admin(Request::CreateChannel(name.into(), "voice")),
                |v| matches!(v,ResultView::Admin(Panel::UpdatedChannel(r)) if r.kind=="voice"),
            )
            .await;
    }
    let boot: Value = guest
        .get(format!("{origin}/api/bootstrap"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let server = boot["server"]["id"].as_str().unwrap();
    let url = format!(
        "{}/hubs/app?serverId={server}",
        origin.replace("http://", "ws://")
    );
    let mut req = url.into_client_request().unwrap();
    let headers = req.headers_mut();
    headers.insert("cookie", cookie);
    headers.insert("origin", origin.parse().unwrap());
    headers.insert("sec-websocket-protocol", "stellarr.v1".parse().unwrap());
    headers.insert("x-stellarr-client", "desktop-linux".parse().unwrap());
    headers.insert(
        "x-stellarr-client-version",
        env!("CARGO_PKG_VERSION").parse().unwrap(),
    );
    let (mut socket, _) = tokio_tungstenite::connect_async(req).await.unwrap();
    let source = &boot["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == "west")
        .unwrap()["id"];
    while let Some(Ok(Message::Text(data))) = socket.next().await {
        let frame: Value = serde_json::from_str(&data).unwrap();
        match frame["type"].as_str() {
            Some("ready") => socket
                .send(Message::text(
                    json!({"type":"call","id":1,"method":"JoinVoice","args":[source]}).to_string(),
                ))
                .await
                .unwrap(),
            Some("error") => panic!("guest could not join voice"),
            Some("result") => break,
            _ => {}
        }
    }
    let roster = |r: &Roster| {
        r.channels
            .iter()
            .find(|c| c.name == "east")
            .unwrap()
            .clone()
    };
    let pending = std::cell::RefCell::new(None);
    reader
        .operation(Op::Admin(Request::VoiceMembers(None)), |v| {
            let ResultView::Admin(Panel::VoiceMembers(r)) = v else {
                return false;
            };
            let from = r
                .channels
                .iter()
                .find(|c| c.name == "west")
                .unwrap()
                .clone();
            let member = r.people[&from.id][0].clone();
            assert_eq!(member.display_name, "Host");
            pending.replace(Some(Change {
                member,
                from,
                to: Some(roster(r)),
            }));
            true
        })
        .await;
    let change = pending.take().unwrap();
    let from = change.to.clone().unwrap();
    let member = change.member.clone();
    let op = |change| Op::Admin(Request::VoiceMembers(Some(Box::new(change))));
    reader.operation(op(change),|v|matches!(v,ResultView::Admin(Panel::VoiceMembers(r)) if r.people[&from.id].contains(&member))).await;
    reader.operation(op(Change{from,member,to:None}),|v|matches!(v,ResultView::Admin(Panel::VoiceMembers(r)) if r.people.values().all(Vec::is_empty))).await;
    socket.close(None).await.unwrap();
}
