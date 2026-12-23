use crate::{
    ACCESS, INVALID, NETWORK, ResultWire, SESSION,
    http::{Api, KIND, VERSION},
    journal,
};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;
use tokio::{
    sync::{Notify, mpsc, watch},
    time::{Duration, Instant, sleep, sleep_until, timeout},
};
use tokio_tungstenite::{
    Connector, connect_async_tls_with_config,
    tungstenite::{Error, Message, client::IntoClientRequest, protocol::WebSocketConfig},
};

const PROTOCOL: &str = "stellarr.v1";
const PROTOCOL_HEADER: &str = "sec-websocket-protocol";
const MAX_FRAME: usize = 160 * 1024;
const READY: Duration = Duration::from_secs(20);
const JOIN: Duration = Duration::from_secs(15);
const SILENCE: Duration = Duration::from_secs(45);

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Frame {
    Ready,
    Ping,
    Event { name: String, data: Value },
    Result { id: u64 },
    Error { id: u64 },
}

pub enum Update {
    Joined(String),
    Event(String, Value),
    Retrying,
    End(&'static str),
}

pub struct Mailbox {
    pub select: watch::Sender<String>,
    pub typing: mpsc::Sender<(String, std::time::Instant)>,
    /// Something waits for a lost connection: the next attempt comes a second
    /// after the last one, however long its pause was to be.
    pub hurry: Arc<Notify>,
    pub updates: mpsc::Receiver<Update>,
}

/// What the log gets of the connection to the hub: that it stands, that it is
/// lost and why, and how long either lasted.
#[derive(Default)]
struct Told {
    up: Option<Instant>,
    down: Option<Instant>,
    /// Why the connection that stood ended, where the error alone does not
    /// say it.
    why: Option<String>,
}
impl Told {
    fn stands(&mut self) {
        let text = match self.down.take() {
            Some(since) => format!("hub: back after {:.1} s", since.elapsed().as_secs_f32()),
            None => "hub: connected".into(),
        };
        self.up = Some(Instant::now());
        journal::tell(HUB, text)
    }
    fn ends(&mut self, error: &'static str) {
        let why = self.why.take().unwrap_or_else(|| error.into());
        let Some(up) = self.up.take() else {
            // Why it did not come to be is told by `open`.
            self.down.get_or_insert_with(Instant::now);
            return;
        };
        self.down = Some(Instant::now());
        let lasted = up.elapsed().as_secs();
        journal::tell(HUB, format!("hub: lost after {lasted} s: {why}"))
    }
}
const HUB: &str = "turns of the hub's connection";

/// `own` is the account's availability: told at once and on every connection.
pub fn start(api: Arc<Api>, channel: String, mut own: watch::Receiver<Option<String>>) -> Mailbox {
    let (typing, mut notices) = mpsc::channel(1);
    let (select, mut selected) = watch::channel(channel);
    let (tx, rx) = mpsc::channel(64);
    let hurry = Arc::new(Notify::new());
    let hurried = hurry.clone();
    tokio::spawn(async move {
        let mut backoff = 1;
        let mut told = Told::default();
        loop {
            // A server switch drops the receiver, even during a handshake.
            let error = tokio::select! {
                _=tx.closed()=>break,
                e=connect(&api,&mut selected,&tx,&mut backoff,&mut notices,&mut own,&mut told)=>e,
            };
            told.ends(error.err().unwrap_or(INVALID));
            if error != Err(NETWORK) {
                let _ = tx.send(Update::End(error.err().unwrap_or(INVALID))).await;
                break;
            }
            if tx.send(Update::Retrying).await.is_err() {
                break;
            }
            tokio::select! {
                _=tx.closed()=>break,
                _=sleep(Duration::from_secs(backoff))=>{}
                _=async{sleep(Duration::from_secs(1)).await;hurried.notified().await}=>{}
            }
            backoff = (backoff * 2).min(30);
        }
    });
    Mailbox {
        select,
        typing,
        hurry,
        updates: rx,
    }
}

async fn connect(
    api: &Api,
    selected: &mut watch::Receiver<String>,
    tx: &mpsc::Sender<Update>,
    backoff: &mut u64,
    typing: &mut mpsc::Receiver<(String, std::time::Instant)>,
    presence: &mut watch::Receiver<Option<String>>,
    told: &mut Told,
) -> ResultWire<()> {
    let mut socket = open(api).await?;
    // Never replay typing from the connection we just lost.
    let _ = typing.try_recv();
    // The server may have forgotten the availability: say it again.
    presence.mark_changed();
    let mut id = 0;
    let mut pending = None;
    let mut deadline = Instant::now() + READY;
    loop {
        let frame = tokio::select! {
            _ = sleep_until(deadline) => {
                told.why = Some("silent for too long".into());
                return Err(NETWORK)
            }
            result = selected.changed(), if id > 0 => {
                result.map_err(|_| INVALID)?;
                None
            }
            Some((room,at))=typing.recv()=>{
                if id>0 && pending.is_none() && !room.is_empty()
                    && !selected.has_changed().unwrap_or(true)
                    && *selected.borrow()==room && at.elapsed()<Duration::from_millis(500) {
                    tell(&mut socket,"SendTyping",&room).await?;
                }
                // Sending must not postpone the inbound heartbeat deadline.
                continue;
            }
            changed = presence.changed(), if id > 0 => {
                changed.map_err(|_| INVALID)?;
                let own = presence.borrow_and_update().clone();
                if let Some(own) = own {
                    tell(&mut socket, "SetPresence", &own).await?;
                }
                continue;
            }
            message = socket.next() => match message {
                Some(Ok(Message::Text(data))) => {
                    Some(serde_json::from_str::<Frame>(&data).map_err(|_| INVALID)?)
                }
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => continue,
                Some(Ok(Message::Close(Some(close)))) => {
                    let code = u16::from(close.code);
                    told.why = Some(format!("closed with code {code}"));
                    return Err(match code {
                        4401 => SESSION,
                        4406 | 1002 | 1007 | 1009 => INVALID,
                        _ => NETWORK,
                    })
                }
                Some(Ok(Message::Binary(_))) => return Err(INVALID),
                Some(Err(error)) => {
                    told.why = Some(error.to_string());
                    return Err(NETWORK)
                }
                _ => {
                    told.why = Some("closed without a code".into());
                    return Err(NETWORK)
                }
            },
        };
        match frame {
            Some(Frame::Ready) if id != 0 => return Err(INVALID),
            Some(Frame::Ready) | None => {
                if id == 0 {
                    told.stands()
                }
                let channel = selected.borrow_and_update().clone();
                id += 1;
                // Ready authenticates the server-wide hub. A server may have
                // no visible text room. Keep receiving presence, calls and DMs.
                if channel.is_empty() {
                    *backoff = 1;
                    tx.send(Update::Joined(channel))
                        .await
                        .map_err(|_| INVALID)?;
                    deadline = Instant::now() + SILENCE;
                    continue;
                }
                let call = json!({"type":"call","id":id,"method":"JoinChannel","args":[channel]});
                pending = Some(channel);
                timeout(JOIN, socket.send(Message::text(call.to_string())))
                    .await
                    .map_err(|_| NETWORK)?
                    .map_err(|_| NETWORK)?;
                deadline = Instant::now() + JOIN;
            }
            _ if id == 0 => return Err(INVALID),
            Some(Frame::Result { id: reply }) if reply == id => {
                let channel = pending.take().ok_or(INVALID)?;
                *backoff = 1;
                tx.send(Update::Joined(channel))
                    .await
                    .map_err(|_| INVALID)?;
            }
            Some(Frame::Error { id: reply }) if reply == id => return Err(ACCESS),
            Some(Frame::Event { name, data }) => {
                tx.send(Update::Event(name, data))
                    .await
                    .map_err(|_| INVALID)?;
            }
            _ => {}
        }
        if pending.is_none() {
            deadline = Instant::now() + SILENCE
        }
    }
}

/// Calls a method of the hub without waiting for its answer.
async fn tell(socket: &mut Hub, method: &str, value: &str) -> ResultWire<()> {
    let call = json!({"type":"send","method":method,"args":[value]});
    timeout(
        Duration::from_secs(2),
        socket.send(Message::text(call.to_string())),
    )
    .await
    .map_err(|_| NETWORK)?
    .map_err(|_| NETWORK)
}

pub(super) type Hub =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;
pub(super) async fn open(api: &Api) -> ResultWire<Hub> {
    let mut url = reqwest::Url::parse(&format!("{}/hubs/app", api.origin)).map_err(|_| INVALID)?;
    url.set_scheme(if url.scheme() == "https" { "wss" } else { "ws" })
        .map_err(|_| INVALID)?;
    url.query_pairs_mut().append_pair("serverId", &api.server);
    let mut request = url.as_str().into_client_request().map_err(|_| INVALID)?;
    let headers = request.headers_mut();
    headers.insert(PROTOCOL_HEADER, PROTOCOL.parse().unwrap());
    headers.insert("origin", api.origin.parse().map_err(|_| INVALID)?);
    headers.insert("cookie", api.cookie.clone());
    headers.insert("x-stellarr-client", KIND.parse().unwrap());
    headers.insert("x-stellarr-client-version", VERSION.parse().unwrap());
    let config = WebSocketConfig::default()
        .max_frame_size(Some(MAX_FRAME))
        .max_message_size(Some(MAX_FRAME));
    let tls = Connector::Rustls(Arc::new(crate::trust::instance(&api.origin)?));
    let (socket, response) = timeout(
        READY,
        connect_async_tls_with_config(request, Some(config), true, Some(tls)),
    )
    .await
    .inspect_err(|_| journal::tell(HUB, "hub: no connection in time"))
    .map_err(|_| NETWORK)?
    .inspect_err(|error| journal::tell(HUB, format!("hub: no connection: {error}")))
    .map_err(|error| match error {
        Error::Http(r) if r.status() == 401 => SESSION,
        Error::Http(r) if r.status() == 403 => ACCESS,
        // Retrying cannot help; the session ends and names the certificate.
        _ if crate::trust::refused(&api.origin) => crate::trust::REFUSED,
        _ => NETWORK,
    })?;
    if response
        .headers()
        .get(PROTOCOL_HEADER)
        .and_then(|h| h.to_str().ok())
        != Some(PROTOCOL)
    {
        return Err(INVALID);
    }
    Ok(socket)
}

/// An independent connection avoids interleaving call ids with channel joins.
pub(super) async fn decline(api: &Api, id: &str) -> ResultWire<()> {
    timeout(Duration::from_secs(8), async {
        let mut ws = open(api).await?;
        let mut sent = false;
        while let Some(Ok(message)) = ws.next().await {
            if let Message::Text(data) = message {
                match serde_json::from_str::<Frame>(&data).map_err(|_| INVALID)? {
                    Frame::Ready if !sent => {
                        let cmd =
                            json!({"type":"call","id":1,"method":"DeclineDirectCall","args":[id]});
                        ws.send(Message::text(cmd.to_string()))
                            .await
                            .map_err(|_| NETWORK)?;
                        sent = true;
                    }
                    Frame::Result { id: 1 } if sent => return Ok(()),
                    Frame::Error { id: 1 } => return Err(ACCESS),
                    _ => {}
                }
            }
        }
        Err(NETWORK)
    })
    .await
    .map_err(|_| NETWORK)?
}
