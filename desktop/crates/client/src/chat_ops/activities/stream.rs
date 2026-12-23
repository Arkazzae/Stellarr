//! An ActivityRoom read on the hub binds updates to that socket and frame.
//! The lease stays in the room task. Treat events as hints, never commands.
use super::*;
use futures_util::{SinkExt, StreamExt};
use tokio::time::{Duration, timeout};
use tokio_tungstenite::tungstenite::Message;

fn invalidates(event: &Value, frame: &str) -> bool {
    event["type"] == "event"
        && event["name"] == "ActivityRoomUpdate"
        && event["data"]["frame"] == frame
}

impl Room {
    pub(super) async fn watch(&self, wake: mpsc::Sender<()>) {
        if !self.push {
            std::future::pending::<()>().await;
        }
        loop {
            let _ = self.listen(&wake).await;
            tokio::time::sleep(Duration::from_secs(8)).await;
        }
    }

    async fn listen(&self, wake: &mpsc::Sender<()>) -> ResultWire<()> {
        let mut ws = timeout(Duration::from_secs(8), crate::socket::open(&self.host.api))
            .await
            .map_err(|_| NETWORK)??;
        let mut bound = false;
        let mut sent = false;
        loop {
            let item = timeout(Duration::from_secs(if bound { 45 } else { 8 }), ws.next())
                .await
                .map_err(|_| NETWORK)?;
            let msg = item.ok_or(NETWORK)?.map_err(|_| NETWORK)?;
            let Message::Text(text) = msg else { continue };
            let v: Value = serde_json::from_str(&text).map_err(|_| INVALID)?;
            match v["type"].as_str() {
                Some("ready") if !sent => {
                    let mut request = self.lease.clone();
                    request["action"] = json!({"op":"read","frame":self.frame,"roomEvents":true});
                    let call = json!({"type":"call","id":1,"method":"ActivityRoom","args":[self.place,request]});
                    ws.send(Message::text(call.to_string()))
                        .await
                        .map_err(|_| NETWORK)?;
                    sent = true;
                }
                Some("result") if sent && v["id"] == 1 && v["value"]["value"].is_object() => {
                    bound = true;
                    let _ = wake.try_send(());
                }
                Some("result" | "error") => return Err(INVALID),
                Some("event") if bound && invalidates(&v, &self.frame) => {
                    let _ = wake.try_send(());
                }
                _ => {}
            }
        }
    }
}

#[test]
fn activity_room_update_is_frame_bound() {
    let v = json!({"type":"event","name":"ActivityRoomUpdate","data":{"frame":"current","message":{"op":"write"}}});
    assert!(invalidates(&v, "current"));
    assert!(!invalidates(&v, "old"));
    assert!(!invalidates(
        &json!({"type":"result","data":{"frame":"current"}}),
        "current"
    ));
}

#[tokio::test]
async fn activity_room_subscription_wakes_only_its_own_reader() {
    use tokio_tungstenite::{
        accept_hdr_async,
        tungstenite::handshake::server::{Request, Response},
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let api = Api {
        client: reqwest::Client::new(),
        origin: format!("http://{}", listener.local_addr().unwrap()),
        server: "test".into(),
        cookie: "test=fixture".parse().unwrap(),
    };
    let room = Room {
        host: Host {
            api,
            base: String::new(),
            me: "local".into(),
            answered: Arc::default(),
        },
        lease: json!({"access":"fixture","install":"quiz"}),
        launch: Value::Null,
        files: None,
        frame: "frame-1".into(),
        personal: true,
        push: true,
        place: "personal".into(),
        live: None,
    };
    let (wake, mut rx) = mpsc::channel(1);
    let watch = tokio::spawn(async move { room.watch(wake).await });
    timeout(Duration::from_secs(3), async {
        let (tcp, _) = listener.accept().await.unwrap();
        let mut ws = accept_hdr_async(tcp, |_: &Request, mut resp: Response| {
            resp.headers_mut()
                .insert("sec-websocket-protocol", "stellarr.v1".parse().unwrap());
            Ok(resp)
        })
        .await
        .unwrap();
        ws.send(Message::text(r#"{"type":"ready"}"#)).await.unwrap();
        let req: Value =
            serde_json::from_str(ws.next().await.unwrap().unwrap().to_text().unwrap()).unwrap();
        assert_eq!(req["method"], "ActivityRoom");
        assert_eq!(req["args"][0], "personal");
        assert_eq!(
            req["args"][1]["action"],
            json!({"op":"read","frame":"frame-1","roomEvents":true})
        );
        ws.send(Message::text(
            r#"{"type":"result","id":1,"value":{"value":{}}}"#,
        ))
        .await
        .unwrap();
        assert_eq!(rx.recv().await, Some(()));
        for frame in ["old", "frame-1"] {
            ws.send(Message::text(
                json!({"type":"event","name":"ActivityRoomUpdate","data":{"frame":frame}})
                    .to_string(),
            ))
            .await
            .unwrap();
            if frame == "old" {
                assert!(timeout(Duration::from_millis(75), rx.recv()).await.is_err())
            } else {
                assert_eq!(rx.recv().await, Some(()))
            }
        }
    })
    .await
    .unwrap();
    watch.abort();
}
