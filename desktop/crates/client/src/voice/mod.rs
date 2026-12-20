//! Server voice only. Each join owns an independent hub socket. Dropping the
//! future closes that seat, RTP transport, and both devices together.
mod audio;
mod peer;
use super::{
    Channel, Event, INVALID, NETWORK, Output, ResultWire,
    http::Api,
    socket::{self, Hub},
};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{sync::watch, time::timeout};
use tokio_tungstenite::tungstenite::Message;
const DEVICE: &str = "Urządzenie audio jest niedostępne. Sprawdź uprawnienia i ustawienia systemu.";
const LOST: &str = "Połączenie głosowe zostało zakończone.";
const CONNECT: &str = "Nie udało się połączyć z kanałem głosowym.";

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Member {
    pub user_id: String,
    pub display_name: String,
    pub muted: bool,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Roster {
    channel_id: String,
    sequence: i64,
    participants: Vec<Member>,
}
#[derive(Debug)]
pub enum Update {
    Roster(Roster),
    Connected(u64),
    Failed(u64, &'static str),
}
#[derive(Clone, Debug)]
pub(super) struct Target {
    generation: u64,
    id: String,
    muted: bool,
    deaf: bool,
}
type Receiver = watch::Receiver<Option<Target>>;
#[derive(Debug)]
pub struct Controller {
    tx: watch::Sender<Option<Target>>,
    pub rooms: Vec<Channel>,
    pub members: HashMap<String, Vec<Member>>,
    sequences: HashMap<String, i64>,
    generation: u64,
    pub current: Option<usize>,
    pub connected: bool,
    pub muted: bool,
    pub deaf: bool,
}
pub(super) fn controller(
    rooms: Vec<Channel>,
    members: HashMap<String, Vec<Member>>,
) -> (Controller, Receiver) {
    let (tx, rx) = watch::channel(None);
    (
        Controller {
            tx,
            rooms,
            members,
            sequences: HashMap::new(),
            generation: 0,
            current: None,
            connected: false,
            muted: true,
            deaf: false,
        },
        rx,
    )
}
impl Controller {
    pub fn select(&mut self, room: Option<usize>) {
        self.generation += 1;
        self.current = room.filter(|i| *i < self.rooms.len());
        self.muted = true;
        self.deaf = false;
        self.connected = false;
        self.send();
    }
    pub fn mute(&mut self) {
        if self.connected && !self.deaf {
            self.muted = !self.muted;
            self.send();
        }
    }
    pub fn deafen(&mut self) {
        if self.connected {
            self.deaf = !self.deaf;
            self.muted = true;
            self.send();
        }
    }
    fn send(&self) {
        let _ = self.tx.send(self.current.map(|i| Target {
            generation: self.generation,
            id: self.rooms[i].id.clone(),
            muted: self.muted,
            deaf: self.deaf,
        }));
    }
    pub fn update(&mut self, u: Update) -> Option<&'static str> {
        match u {
            Update::Roster(r)
                if self.rooms.iter().any(|c| c.id == r.channel_id)
                    && self
                        .sequences
                        .get(&r.channel_id)
                        .is_none_or(|s| *s < r.sequence) =>
            {
                self.sequences.insert(r.channel_id.clone(), r.sequence);
                self.members.insert(r.channel_id, r.participants);
            }
            Update::Connected(g) if g == self.generation => self.connected = true,
            Update::Failed(g, msg) if g == self.generation => {
                self.select(None);
                return Some(msg);
            }
            _ => {}
        }
        None
    }
}
pub(super) async fn serve(api: Arc<Api>, mut rx: Receiver, out: &Output) {
    loop {
        let next = rx.borrow_and_update().clone();
        let Some(target) = next else {
            if rx.changed().await.is_err() {
                break;
            }
            continue;
        };
        let generation = target.generation;
        let mut settings = rx.clone();
        let cancel = async {
            while rx.changed().await.is_ok() {
                if rx
                    .borrow()
                    .as_ref()
                    .is_none_or(|t| t.generation != generation)
                {
                    return;
                }
            }
        };
        tokio::select! {
            biased;
            _=cancel=> {if rx.has_changed().is_err(){break}},
            result=join(&api,&target,&mut settings,out)=> {
                out.emit(Event::Voice(Update::Failed(generation,result.err().unwrap_or(LOST)))).await;
                if rx.changed().await.is_err(){break}
            }
        }
    }
    std::future::pending::<()>().await
}
struct Link {
    ws: Hub,
    channel: String,
    session: String,
    id: u64,
}
impl Link {
    async fn call(&mut self, method: &str, args: Value) -> ResultWire<()> {
        self.id += 1;
        let message = json!({"type":"call","id":self.id,"method":method,"args":args});
        timeout(
            Duration::from_secs(3),
            self.ws.send(Message::text(message.to_string())),
        )
        .await
        .map_err(|_| NETWORK)?
        .map_err(|_| NETWORK)
    }
    async fn read(&mut self) -> ResultWire<Value> {
        loop {
            match self.ws.next().await {
                Some(Ok(Message::Text(t))) => {
                    let v: Value = serde_json::from_str(&t).map_err(|_| INVALID)?;
                    if v["type"] == "error" {
                        return Err(CONNECT);
                    }
                    if v["type"] == "event"
                        && matches!(
                            v["name"].as_str(),
                            Some(
                                "VoiceChannelKicked"
                                    | "VoiceSessionReplaced"
                                    | "MediaSessionClosed"
                            )
                        )
                        && v["data"]["channelId"] == self.channel
                    {
                        return Err(LOST);
                    }
                    return Ok(v);
                }
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => continue,
                _ => return Err(LOST),
            }
        }
    }
    async fn invoke(&mut self, method: &str) -> ResultWire<Value> {
        self.call(method, json!([self.channel])).await?;
        loop {
            let reply = self.read().await?;
            if reply["type"] == "result" && reply["id"] == self.id {
                return Ok(reply["value"].clone());
            }
        }
    }
    async fn signal(&mut self, kind: &str, payload: Value) -> ResultWire<()> {
        self.call(if kind=="state"{"SendVoiceSignal"}else{"SendMediaSignal"},json!([{"channelId":self.channel,"sessionId":self.session,"kind":kind,"protocolVersion":1,"payload":payload.to_string()}])).await
    }
}
async fn join(api: &Api, target: &Target, settings: &mut Receiver, out: &Output) -> ResultWire<()> {
    let mut link = timeout(Duration::from_secs(20), async {
        let mut link = Link {
            ws: socket::open(api).await?,
            channel: target.id.clone(),
            session: String::new(),
            id: 0,
        };
        if link.read().await?["type"] != "ready" {
            return Err(INVALID);
        }
        link.invoke("JoinVoice").await?;
        link.session = link.invoke("OpenMediaSession").await?["sessionId"]
            .as_str()
            .ok_or(INVALID)?
            .to_string();
        link.signal("state", json!({"muted":true})).await?;
        Ok(link)
    })
    .await
    .map_err(|_| CONNECT)??;
    peer::run(&mut link, target, settings, out).await
}
