//! A call whose connection to the hub is lost, against a hub on loopback.
use super::*;
use crate::e2ee::CallKeys;
use tokio_tungstenite::{WebSocketStream, tungstenite::protocol::CloseFrame};

pub(in crate::voice) type Ws = WebSocketStream<tokio::net::TcpStream>;

pub(in crate::voice) struct Call {
    pub ui: Controller,
    pub updates: mpsc::Receiver<Event>,
    hub: TcpListener,
}
impl Call {
    pub async fn greet(&self) -> Ws {
        let (tcp, _) = self.hub.accept().await.unwrap();
        accept_hdr_async(tcp, |_: &Request, mut resp: Response| {
            resp.headers_mut()
                .insert("sec-websocket-protocol", "stellarr.v1".parse().unwrap());
            Ok(resp)
        })
        .await
        .unwrap()
    }
    /// What the call tells until `last`, which must come before its end.
    pub async fn until(&mut self, last: impl Fn(&Update) -> bool) {
        loop {
            match self.updates.recv().await {
                Some(Event::Voice(update)) if last(&update) => {
                    self.ui.update(update);
                    return;
                }
                Some(Event::Voice(Update::Failed(_, why))) => panic!("the call ended: {why}"),
                Some(Event::Voice(update)) => _ = self.ui.update(update),
                other => panic!("{other:?}"),
            }
        }
    }
    pub async fn ended(&mut self) -> &'static str {
        loop {
            if let Some(Event::Voice(update)) = self.updates.recv().await {
                if let Update::Failed(1, why) = update {
                    return why;
                }
                self.ui.update(update);
            }
        }
    }
    /// The call has ended and tries nothing more.
    pub async fn stays_away(&self) {
        let next = timeout(Duration::from_millis(200), self.hub.accept()).await;
        assert!(next.is_err(), "it came back");
    }
}
pub(super) fn away(is: bool) -> impl Fn(&Update) -> bool {
    move |update| matches!(update, Update::Reconnecting(1, away) if *away == is)
}
pub(in crate::voice) async fn say(ws: &mut Ws, frame: Value) {
    ws.send(Message::text(frame.to_string())).await.unwrap();
}
/// Answers the call's next request, which has to be `method`.
pub(in crate::voice) async fn answer(ws: &mut Ws, method: &str, value: Value) -> Value {
    let req = request(ws).await;
    assert_eq!(req["method"], method);
    say(ws, json!({"type":"result","id":req["id"],"value":value})).await;
    req["args"][0].clone()
}
pub(super) async fn quiet(ws: &mut Ws) {
    let next = timeout(Duration::from_millis(200), ws.next()).await;
    assert!(next.is_err(), "{next:?}");
}
/// The seat's own part of coming back: how it stands, then a new session.
pub(super) async fn settled(ws: &mut Ws, room: &str) -> Value {
    let state = answer(ws, "SendVoiceSignal", Value::Null).await;
    assert_eq!(
        (&state["kind"], &state["channelId"]),
        (&json!("state"), &json!(room))
    );
    let opened = json!({"sessionId":"sid2"});
    assert_eq!(answer(ws, "OpenMediaSession", opened).await, room);
    let offer = answer(ws, "SendMediaSignal", Value::Null).await;
    assert_eq!(
        (&offer["sessionId"], &offer["kind"]),
        (&json!("sid2"), &json!("offer"))
    );
    serde_json::from_str(state["payload"].as_str().unwrap()).unwrap()
}

/// Runs a call that `join` began against the hub `script` plays. `keys`
/// answers for the chat, by the number of the question.
pub(in crate::voice) async fn against<S: Future<Output = ()>>(
    join: impl FnOnce(&mut Controller),
    keys: impl Fn(u32) -> ResultWire<Arc<crate::e2ee::Epoch>>,
    script: impl FnOnce(Call, watch::Sender<()>, mpsc::UnboundedReceiver<u32>) -> S,
) {
    let hub = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let api = Api {
        origin: format!("http://{}", hub.local_addr().unwrap()),
        cookie: "mock=only".parse().unwrap(),
        server: "srv".into(),
        client: Default::default(),
    };
    let (mut ui, rx) = controls();
    join(&mut ui);
    let (events, updates) = mpsc::channel(100);
    let output = Output {
        events,
        wake: Box::new(|| {}),
    };
    let mail = outbox::Outbox::default();
    let (ends, locked) = watch::channel(());
    let (requests, mut asked) = mpsc::channel::<CallKeys>(1);
    let (told, questions) = mpsc::unbounded_channel();
    let chat = async {
        let mut n = 0;
        while let Some(ask) = asked.recv().await {
            let reply = match ask {
                CallKeys::Start(_, _, reply) | CallKeys::Epoch(_, _, reply) => reply,
                CallKeys::Plain(_, _, reply) => {
                    reply.send(Ok(())).unwrap();
                    continue;
                }
                _ => panic!("nothing here follows or looks up keys"),
            };
            n += 1;
            let _ = reply.send(keys(n));
            let _ = told.send(n);
        }
        std::future::pending::<()>().await
    };
    let call = Call { ui, updates, hub };
    tokio::select! {
        _ = run_calls(Arc::new(api), rx, &mail, locked, requests) => panic!(),
        _ = mail.forward(&output) => unreachable!(),
        _ = chat => unreachable!(),
        _ = script(call, ends, questions) => {}
        _ = tokio::time::sleep(Duration::from_secs(30)) => panic!("hub timeout")
    }
}
pub(in crate::voice) fn no_keys(_: u32) -> ResultWire<Arc<crate::e2ee::Epoch>> {
    Err(LOST)
}
pub(super) fn room(ui: &mut Controller) {
    ui.select(Some(0))
}
/// The new session a call that stands asks for on Reconnect, and how it
/// says it stands: what the settings changed goes to the old session first.
pub(super) async fn repaired(ws: &mut Ws) -> Value {
    loop {
        let req = request(ws).await;
        assert_ne!(req["method"], "JoinVoice", "the seat was never left");
        let opens = req["method"] == "OpenMediaSession";
        let value = opens.then(|| json!({"sessionId":"sid2"}));
        say(ws, json!({"type":"result","id":req["id"],"value":value})).await;
        if opens {
            break;
        }
    }
    let state = answer(ws, "SendVoiceSignal", Value::Null).await;
    let offer = answer(ws, "SendMediaSignal", Value::Null).await;
    assert_eq!(offer["sessionId"], "sid2");
    serde_json::from_str(state["payload"].as_str().unwrap()).unwrap()
}

#[tokio::test]
async fn a_lost_connection_keeps_the_call_and_takes_its_seat_again() {
    against(room, no_keys, |mut call, _ends, _| async move {
        let mut ws = call.greet().await;
        seat_with_offer(&mut ws).await;
        call.ui.update(Update::Connected(1));
        // Gone without a goodbye, and still gone the next two times.
        drop(ws);
        call.until(away(true)).await;
        assert!(call.ui.reconnecting() && call.ui.connected);
        // What is done meanwhile counts, and is said once somebody hears it.
        call.ui.mute();
        for _ in 0..2 {
            drop(call.hub.accept().await.unwrap());
        }
        let mut ws = call.greet().await;
        say(&mut ws, json!({"type":"ready"})).await;
        answer(&mut ws, "GetRtcClock", json!(board::now_ms())).await;
        assert_eq!(answer(&mut ws, "JoinVoice", Value::Null).await, "room");
        assert_eq!(settled(&mut ws, "room").await["muted"], true);
        call.until(away(false)).await;
        assert!(!call.ui.reconnecting() && call.ui.muted);
        assert_eq!(call.ui.current, Some(0));
        // A server that goes down for a restart says so, and is awaited too.
        let code = 1012.into();
        let reason = "".into();
        ws.close(Some(CloseFrame { code, reason })).await.unwrap();
        call.until(away(true)).await;
        call.greet().await;
    })
    .await
}

#[tokio::test]
async fn the_server_ends_a_call_on_its_way_back() {
    let event = |name: &str, data: Value| Some(json!({"type":"event","name":name,"data":data}));
    let here = json!({"channelId":"room"});
    for (said, why) in [
        (event("SessionEnded", json!({})), LOST),
        (event("VoiceSessionReplaced", here.clone()), REPLACED),
        (event("VoiceChannelKicked", here), KICKED),
        (
            event(
                "VoiceChannelMoved",
                json!({"fromChannelId":"room","toChannelId":"other"}),
            ),
            MOVED,
        ),
        (
            event("PermissionsChanged", json!({"serverId":"srv"})),
            REVOKED,
        ),
        // The session is not known any more.
        (None, LOST),
    ] {
        against(room, no_keys, |mut call, _ends, _| async move {
            let mut ws = call.greet().await;
            seat_with_offer(&mut ws).await;
            drop(ws);
            call.until(away(true)).await;
            if let Some(said) = said {
                let mut ws = call.greet().await;
                say(&mut ws, json!({"type":"ready"})).await;
                answer(&mut ws, "GetRtcClock", json!(board::now_ms())).await;
                // Heard before the seat was confirmed, it counts all the same.
                let join = request(&mut ws).await;
                say(&mut ws, said).await;
                say(
                    &mut ws,
                    json!({"type":"result","id":join["id"],"value":null}),
                )
                .await;
                assert_eq!(call.ended().await, why);
            } else {
                let (mut http, _) = call.hub.accept().await.unwrap();
                let _ = http.read(&mut [0; 2048]).await.unwrap();
                let refusal = b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\n\r\n";
                http.write_all(refusal).await.unwrap();
                assert_eq!(call.ended().await, why);
            }
            call.stays_away().await;
        })
        .await
    }
}

#[tokio::test]
async fn a_connection_closed_for_good_ends_the_call() {
    for code in [1000u16, 4401, 4406] {
        against(room, no_keys, |mut call, _ends, _| async move {
            let mut ws = call.greet().await;
            seat_with_offer(&mut ws).await;
            let code = code.into();
            let reason = "".into();
            ws.close(Some(CloseFrame { code, reason })).await.unwrap();
            assert_eq!(call.ended().await, LOST);
            call.stays_away().await;
        })
        .await
    }
}

#[tokio::test]
async fn a_refused_seat_is_told_and_asked_for_on_the_next_connection() {
    against(room, no_keys, |mut call, _ends, _| async move {
        let mut ws = call.greet().await;
        seat_with_offer(&mut ws).await;
        call.ui.update(Update::Connected(1));
        drop(ws);
        let mut ws = call.greet().await;
        say(&mut ws, json!({"type":"ready"})).await;
        answer(&mut ws, "GetRtcClock", json!(board::now_ms())).await;
        let join = request(&mut ws).await;
        assert_eq!(join["method"], "JoinVoice");
        let full = json!({"type":"error","id":join["id"],"code":"refused","message":"Voice room is full."});
        say(&mut ws, full).await;
        call.until(|u| matches!(u, Update::RejoinFailed(1))).await;
        // The notice offers the seat, and the call waits in it.
        let problem = call.ui.problem.clone().unwrap();
        assert_eq!(problem.message, problem::REJOIN_FAILED);
        assert_eq!(problem.seat, Some(problem::Seat::Room("room".into())));
        assert!(call.ui.reconnecting() && call.ui.current == Some(0));
        // Nothing is said from outside the room.
        call.ui.mute();
        quiet(&mut ws).await;
        drop(ws);
        let mut ws = call.greet().await;
        say(&mut ws, json!({"type":"ready"})).await;
        answer(&mut ws, "GetRtcClock", json!(board::now_ms())).await;
        answer(&mut ws, "JoinVoice", Value::Null).await;
        settled(&mut ws, "room").await;
        call.until(away(false)).await;
        assert!(call.ui.problem.is_none());
    })
    .await
}

#[tokio::test]
async fn a_refused_word_about_this_side_is_told_and_ends_nothing() {
    against(room, no_keys, |mut call, _ends, _| async move {
        let mut ws = call.greet().await;
        seat_with_offer(&mut ws).await;
        call.ui.update(Update::Connected(1));
        let refused = |id: &Value| json!({"type":"error","id":id,"code":"refused","message":"Invalid voice signal."});
        say(&mut ws, refused(&json!(4))).await;
        call.until(|u| matches!(u, Update::SignalFailed(1))).await;
        assert_eq!(call.ui.problem.as_ref().unwrap().message, problem::SIGNAL_FAILED);
        assert!(call.ui.connected && call.ui.current == Some(0));
        // The way back says it again, so the notice goes with it.
        drop(ws);
        let mut ws = call.greet().await;
        say(&mut ws, json!({"type":"ready"})).await;
        answer(&mut ws, "GetRtcClock", json!(board::now_ms())).await;
        answer(&mut ws, "JoinVoice", Value::Null).await;
        let state = request(&mut ws).await;
        assert_eq!(state["method"], "SendVoiceSignal");
        call.until(away(false)).await;
        assert!(call.ui.problem.is_none());
        // Refused there too, the seat still gets its session.
        say(&mut ws, refused(&state["id"])).await;
        answer(&mut ws, "OpenMediaSession", json!({"sessionId":"sid2"})).await;
        answer(&mut ws, "SendMediaSignal", Value::Null).await;
        call.until(|u| matches!(u, Update::SignalFailed(1))).await;
    })
    .await
}

fn epoch(id: &str, sequence: u64) -> Value {
    json!({
        "encryption": {"state": "on", "currentEpochId": id},
        "currentEpoch": {"id": id, "sequence": sequence},
    })
}
fn sample(id: &str, sequence: u64) -> ResultWire<Arc<crate::e2ee::Epoch>> {
    let directory = epoch(id, sequence);
    Ok(Arc::new(crate::e2ee::Epoch::sample(
        "dm", "me", "peer", directory,
    )))
}
/// An encrypted private call up to its first offer.
async fn sealed_seat(call: &Call) -> Ws {
    let mut ws = call.greet().await;
    say(&mut ws, json!({"type":"ready"})).await;
    let (mut http, _) = call.hub.accept().await.unwrap();
    let (mut request, mut chunk) = (Vec::new(), [0; 1024]);
    while !request.ends_with(b"\r\n\r\n") {
        let n = http.read(&mut chunk).await.unwrap();
        assert!(n > 0);
        request.extend_from_slice(&chunk[..n]);
    }
    let body = epoch("now", 3).to_string();
    let length = body.len();
    let reply = format!("HTTP/1.1 200 OK\r\nContent-Length: {length}\r\n\r\n{body}");
    http.write_all(reply.as_bytes()).await.unwrap();
    answer(&mut ws, "JoinVoice", Value::Null).await;
    answer(&mut ws, "OpenMediaSession", json!({"sessionId":"sid"})).await;
    answer(&mut ws, "SendVoiceSignal", Value::Null).await;
    answer(&mut ws, "SendMediaSignal", Value::Null).await;
    ws
}

#[tokio::test]
async fn an_encrypted_call_comes_back_encrypted_and_asks_for_the_keys_it_missed() {
    // Its first keys, then an answer the chat had no connection for.
    let keys = |n| match n {
        1 => sample("now", 3),
        2 => Err(NETWORK),
        _ => sample("later", 4),
    };
    let dial = |ui: &mut Controller| ui.call("dm", "Mira", "peer", true);
    against(dial, keys, |mut call, ends, mut asked| async move {
        let ws = sealed_seat(&call).await;
        assert_eq!(asked.recv().await, Some(1));
        drop(ws);
        call.until(away(true)).await;
        let mut ws = call.greet().await;
        say(&mut ws, json!({"type":"ready"})).await;
        // The seat waits for no keys: the call has those it went away with.
        assert_eq!(answer(&mut ws, "JoinVoice", Value::Null).await, "dm");
        assert_eq!(settled(&mut ws, "dm").await["encrypted"], true);
        assert_eq!(asked.recv().await, Some(2));
        assert_eq!(asked.recv().await, Some(3));
        call.until(away(false)).await;
        assert!(call.ui.encrypted());
        // Once answered it asks no more, and the keys going still ends it.
        let more = timeout(Duration::from_millis(300), asked.recv()).await;
        assert!(more.is_err(), "{more:?}");
        ends.send_replace(());
        assert_eq!(call.ended().await, LOST);
    })
    .await
}

#[tokio::test]
async fn reconnect_repairs_an_encrypted_call_that_stands_with_the_keys_it_has() {
    // As the web's `reconnect` (webrtc.ts): the seat stays, and whatever its
    // conversation says by now, no other keys are waited for.
    let keys = |n| if n == 1 { sample("now", 3) } else { Err(LOST) };
    let dial = |ui: &mut Controller| ui.call("dm", "Mira", "peer", true);
    against(dial, keys, |mut call, ends, mut asked| async move {
        // Dropped, it would end the call as the keys going does.
        let _ends = ends;
        let mut ws = sealed_seat(&call).await;
        assert_eq!(asked.recv().await, Some(1));
        call.ui.update(Update::Unheard(1, true));
        call.ui.rejoin();
        assert!(call.ui.problem.is_none() && call.ui.encrypted());
        assert_eq!(repaired(&mut ws).await["encrypted"], true);
        assert!(asked.try_recv().is_err());
        // Where the hub refused the seat, that is asked for again first.
        drop(ws);
        let mut refused = call.greet().await;
        say(&mut refused, json!({"type":"ready"})).await;
        let join = request(&mut refused).await;
        assert_eq!(join["method"], "JoinVoice");
        let full = json!({"type":"error","id":join["id"],"code":"refused","message":"Voice room is full."});
        say(&mut refused, full).await;
        call.until(|u| matches!(u, Update::RejoinFailed(1))).await;
        call.ui.rejoin();
        let mut ws = call.greet().await;
        say(&mut ws, json!({"type":"ready"})).await;
        assert_eq!(answer(&mut ws, "JoinVoice", Value::Null).await, "dm");
        assert_eq!(settled(&mut ws, "dm").await["encrypted"], true);
        call.until(away(false)).await;
        assert!(call.ui.problem.is_none() && call.ui.encrypted());
    })
    .await
}

#[tokio::test]
async fn keys_taken_while_the_hub_is_away_end_an_encrypted_call() {
    let dial = |ui: &mut Controller| ui.call("dm", "Mira", "peer", true);
    let keys = |_| sample("now", 3);
    against(dial, keys, |mut call, ends, _| async move {
        let ws = sealed_seat(&call).await;
        drop(ws);
        call.until(away(true)).await;
        ends.send_replace(());
        assert_eq!(call.ended().await, LOST);
        call.stays_away().await;
    })
    .await
}

#[test]
fn the_controller_keeps_the_call_and_takes_the_lists_of_a_server_that_began_anew() {
    let (mut ui, _rx) = controls();
    let list = |sequence, people: &[&str]| {
        let seated = |id: &&str| Member {
            user_id: id.to_string(),
            ..Default::default()
        };
        Update::Roster(Roster {
            channel_id: "room".into(),
            sequence,
            participants: people.iter().map(seated).collect(),
        })
    };
    let here = |ui: &Controller| ui.members["room"].len();
    ui.select(Some(0));
    ui.update(Update::Connected(1));
    ui.mute();
    ui.update(list(40, &["me", "mira"]));
    ui.update(Update::Reconnecting(0, true));
    assert!(!ui.reconnecting(), "another call's word");
    ui.update(Update::MediaLost(1));
    ui.update(Update::Reconnecting(1, true));
    assert!(ui.reconnecting() && ui.connected && ui.muted);
    assert_eq!((ui.current, here(&ui)), (Some(0), 2));
    ui.update(Update::Reconnecting(1, false));
    assert!(!ui.reconnecting() && ui.problem.is_none());
    ui.update(list(2, &["me"]));
    assert_eq!(here(&ui), 1);
    ui.update(list(1, &["me", "mira"]));
    assert_eq!(here(&ui), 1, "an older list");
    // So do the lists of the rail, read anew after a reconnect.
    ui.seat_lists(HashMap::new());
    ui.update(list(1, &["me", "mira"]));
    assert_eq!(here(&ui), 2);
    ui.update(Update::Reconnecting(1, true));
    ui.select(None);
    assert!(!ui.reconnecting());
}
