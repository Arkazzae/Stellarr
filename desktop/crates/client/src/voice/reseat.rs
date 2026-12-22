//! The call's connection to the hub, and the way back to its seat when that
//! connection is lost.
//!
//! As on the web (webrtc.ts `onRealtimeStatus` and `rejoinAfterReconnect`,
//! websocket.ts), a lost connection does not end the call. The voices and
//! pictures go on for as long as the media server keeps them, the devices
//! stay open, and the same seat is taken again on a new connection, which
//! then gets a media session of its own. What the call says meanwhile goes
//! nowhere: all of it is said anew on the way back.
//!
//! Only the server ends the call: with one of its events, by closing the
//! connection with a code that means it, or by no longer knowing the session.
//!
//! A moderator's move is followed (webrtc.ts `followMove`): the server has
//! put the seat in the other room already, and the call confirms it there on
//! the connection it has. A room that will not have it ends the call.
use super::*;
use peer::random;
use std::{
    collections::VecDeque,
    net::{IpAddr, SocketAddr},
    pin::Pin,
};
use tokio::{net::UdpSocket, time::sleep};
use tokio_tungstenite::tungstenite::Utf8Bytes;

/// The waits before each attempt, in seconds, each stretched by up to a
/// quarter at random (websocket.ts, RETRY_DELAYS_MS and `retryDelay`). The
/// last one repeats for as long as the call lasts.
const WAITS: [u64; 6] = [1, 2, 5, 10, 20, 30];
/// How long the hub may take to greet a connection (READY_TIMEOUT_MS) and to
/// answer a call made on it (CALL_TIMEOUT_MS).
const READY: Duration = Duration::from_secs(20);
const ANSWER: Duration = Duration::from_secs(15);
/// A connection this quiet is lost (SERVER_SILENCE_MS).
const SILENCE: Duration = Duration::from_secs(45);
/// Frames kept for the call while it waits for its seat. A hub that sends
/// more before it answers is tried again.
const MOST: usize = 4096;

fn wait(tries: usize, random: f64) -> Duration {
    let seconds = WAITS[tries.min(WAITS.len() - 1)];
    let wait = Duration::from_secs(seconds).mul_f64(1. + random / 4.);
    // The tests keep the shape of the waits and not their length.
    if cfg!(test) { wait / 20 } else { wait }
}
/// The codes a connection is closed with for good (websocket.ts,
/// TERMINAL_CLOSE_CODES): a goodbye, a protocol this client does not speak,
/// and a session that ended.
fn final_close(code: u16) -> bool {
    matches!(code, 1000 | 1002 | 1007 | 1009 | 4401 | 4406)
}

/// How the call stands with the hub.
#[derive(Default)]
pub(super) enum Line {
    /// It takes its first seat: a connection lost now ends it.
    #[default]
    Joining,
    Seated,
    /// The connection is lost, and this brings the next one.
    Away(Pin<Box<dyn Future<Output = ResultWire<Return>> + Send>>),
    /// On the next connection: what the hub said before it answered about
    /// the seat is still to be heard, and whether it gave the seat.
    Back(VecDeque<Utf8Bytes>, bool),
    /// The hub refused the seat. The connection stays, and only the one after
    /// it asks again, as on the web.
    Refused,
    /// The seat is in another room, where the call asked to confirm it: by
    /// which of its calls, and when.
    Moving(u64, Instant),
}
/// What just became of the connection, for the call to follow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Turn {
    Lost,
    Refused,
    Seated,
    /// A moderator moved the seat, which is still to be confirmed.
    Moved,
    /// It is confirmed in the other room.
    Followed,
}

/// The next connection, and how the hub answered on it.
pub(super) struct Return {
    ws: Hub,
    /// The number of the last call made on it.
    id: u64,
    clock: Option<i64>,
    heard: VecDeque<Utf8Bytes>,
    seated: bool,
}

impl Link {
    /// The call has its seat: from now on a lost connection does not end it.
    pub(super) fn seated(&mut self) {
        self.line = Line::Seated
    }
    /// The call has no seat for now, and nothing it says is heard.
    pub(super) fn away(&self) -> bool {
        !matches!(self.line, Line::Joining | Line::Seated)
    }
    /// The hub refused the seat, and the call waits without one.
    pub(super) fn refused(&self) -> bool {
        matches!(self.line, Line::Refused)
    }
    /// The seat is in the room `to` from now on. What was the last room's is
    /// let go: its people, its media session and whatever was asked there.
    /// Nothing is said yet, as this may be dropped at any point.
    pub(super) fn go_to(&mut self, to: String) {
        self.channel = to;
        self.directory = Directory::new(String::new(), false);
        self.announced.clear();
        self.board.renew(None);
        self.asides.clear();
        self.answers.clear();
        self.forget_session();
        self.unsaid = false;
        if matches!(self.line, Line::Joining) {
            self.moved = true
        } else {
            self.turn = Some(Turn::Moved)
        }
    }
    /// Confirms the seat a move gave.
    pub(super) async fn confirm(&mut self) -> ResultWire<()> {
        self.id += 1;
        (self.since, self.line) = (self.id, Line::Moving(self.id, Instant::now()));
        let join = json!({"type":"call","id":self.id,"method":"JoinVoice","args":[self.channel]});
        let sent = self.ws.send(Message::text(join.to_string()));
        match timeout(Duration::from_secs(3), sent).await {
            Ok(Ok(())) => Ok(()),
            _ => Err(UNFOLLOWED),
        }
    }
    /// Whether the hub's answer `id` is the one the new seat waits for.
    pub(super) fn confirmed(&mut self, id: u64, seated: bool) -> ResultWire<bool> {
        if !matches!(self.line, Line::Moving(asked, _) if asked == id) {
            return Ok(false);
        }
        if !seated {
            return Err(UNFOLLOWED);
        }
        (self.line, self.turn) = (Line::Seated, Some(Turn::Followed));
        Ok(true)
    }
    /// The hub takes too long to confirm the seat a move gave.
    pub(super) fn unconfirmed(&self) -> bool {
        matches!(self.line, Line::Moving(_, since) if since.elapsed() > ANSWER)
    }
    /// Why a call ends whose connection went for good.
    pub(super) fn broken(&self) -> &'static str {
        if matches!(self.line, Line::Moving(..)) {
            UNFOLLOWED
        } else {
            LOST
        }
    }
    /// What became of the connection since this was last asked.
    pub(super) fn turn(&mut self) -> Option<Turn> {
        self.turn.take()
    }
    /// The connection is lost, and the way back begins.
    pub(super) fn lose(&mut self) {
        let (api, channel) = (self.api.clone(), self.channel.clone());
        self.line = Line::Away(Box::pin(way_back(api, channel, self.direct, self.id)));
        self.turn = Some(Turn::Lost);
        self.directory.unseat();
    }
    /// A call could not be sent. Once the seat was taken that means a lost
    /// connection and not the end.
    pub(super) fn unsent(&mut self) -> ResultWire<()> {
        if matches!(self.line, Line::Joining) {
            return Err(NETWORK);
        }
        self.lose();
        Ok(())
    }
    /// Gives a connection up that has been silent since `last`.
    pub(super) fn silent(&mut self, last: Instant) -> bool {
        let quiet = matches!(self.line, Line::Seated | Line::Refused) && last.elapsed() > SILENCE;
        if quiet {
            self.lose()
        }
        quiet
    }
    /// The hub's next message; none once it ended the call. A turn of the
    /// connection comes as a frame of its own, in its place among the others.
    /// Nothing is lost when this is dropped before it gives one.
    pub(super) async fn heard(&mut self) -> Option<Message> {
        loop {
            match &mut self.line {
                Line::Joining | Line::Moving(..) => return self.ws.next().await?.ok(),
                Line::Seated | Line::Refused => match self.ws.next().await {
                    Some(Ok(Message::Close(Some(close)))) if final_close(close.code.into()) => {
                        return None;
                    }
                    None | Some(Err(_) | Ok(Message::Close(_))) => {
                        self.lose();
                        return Some(turned());
                    }
                    Some(Ok(message)) => return Some(message),
                },
                Line::Away(back) => {
                    let back = back.as_mut().await.ok()?;
                    self.take(back)
                }
                Line::Back(heard, seated) => {
                    if let Some(text) = heard.pop_front() {
                        return Some(Message::Text(text));
                    }
                    (self.line, self.turn) = if *seated {
                        (Line::Seated, Some(Turn::Seated))
                    } else {
                        (Line::Refused, Some(Turn::Refused))
                    };
                    return Some(turned());
                }
            }
        }
    }
    fn take(&mut self, back: Return) {
        (self.ws, self.id) = (back.ws, back.id);
        // What was asked on the last connection is not answered on this one.
        self.media.clear();
        self.asides.clear();
        self.answers.clear();
        self.board.renew(back.clock);
        self.line = Line::Back(back.heard, back.seated);
    }
}
fn turned() -> Message {
    Message::text(r#"{"type":"line"}"#)
}

/// Tries until the hub answers about the seat. Only an answer that ends the
/// session comes back as an error.
async fn way_back(api: Api, channel: String, direct: bool, mut id: u64) -> ResultWire<Return> {
    let mut tries = 0;
    loop {
        sleep(wait(tries, random())).await;
        tries += 1;
        match seat(&api, &channel, direct, &mut id, &mut tries).await {
            Err(NETWORK) => {}
            answered => return answered,
        }
    }
}
async fn seat(
    api: &Api,
    channel: &str,
    direct: bool,
    id: &mut u64,
    tries: &mut usize,
) -> ResultWire<Return> {
    let mut ws = socket::open(api).await?;
    let mut heard = VecDeque::new();
    let greeting = async {
        loop {
            let (text, frame) = frame(&mut ws).await?;
            if frame["type"] == "ready" {
                return ResultWire::Ok(());
            }
            keep(&mut heard, text)?;
        }
    };
    timeout(READY, greeting).await.map_err(|_| NETWORK)??;
    // The hub is there again: whatever comes next, the waits start over.
    *tries = 0;
    let mut clock = None;
    // The soundboard's clock, which private calls have no use for.
    if !direct {
        let before = board::now_ms();
        let now = ask(&mut ws, &mut heard, id, "GetRtcClock", json!([])).await?;
        clock = now
            .and_then(|now| now.as_i64())
            .map(|now| board::ahead(now, before));
    }
    let answer = ask(&mut ws, &mut heard, id, "JoinVoice", json!([channel])).await?;
    Ok(Return {
        ws,
        id: *id,
        clock,
        heard,
        seated: answer.is_some(),
    })
}
/// The hub's answer to one call, or none when it refused. The rest of what
/// it says until then is kept for the call.
async fn ask(
    ws: &mut Hub,
    heard: &mut VecDeque<Utf8Bytes>,
    id: &mut u64,
    method: &str,
    args: Value,
) -> ResultWire<Option<Value>> {
    *id += 1;
    let call = json!({"type":"call","id":*id,"method":method,"args":args});
    let answer = async {
        let sent = ws.send(Message::text(call.to_string())).await;
        sent.map_err(|_| NETWORK)?;
        loop {
            let (text, mut frame) = frame(ws).await?;
            if frame["id"] == *id {
                if frame["type"] == "result" {
                    return Ok(Some(frame["value"].take()));
                }
                if frame["type"] == "error" {
                    return Ok(None);
                }
            }
            keep(heard, text)?;
        }
    };
    timeout(ANSWER, answer).await.map_err(|_| NETWORK)?
}
fn keep(heard: &mut VecDeque<Utf8Bytes>, text: Utf8Bytes) -> ResultWire<()> {
    if heard.len() >= MOST {
        return Err(NETWORK);
    }
    heard.push_back(text);
    Ok(())
}
async fn frame(ws: &mut Hub) -> ResultWire<(Utf8Bytes, Value)> {
    loop {
        match ws.next().await {
            Some(Ok(Message::Text(text))) => {
                let frame = serde_json::from_str(&text).map_err(|_| INVALID)?;
                return Ok((text, frame));
            }
            Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
            Some(Ok(Message::Binary(_))) => return Err(INVALID),
            Some(Ok(Message::Close(Some(close)))) if final_close(close.code.into()) => {
                return Err(LOST);
            }
            _ => return Err(NETWORK),
        }
    }
}

/// Where the call's media goes out: the way its connection to the hub goes,
/// which after a lost one may be another network.
pub(super) struct Place {
    pub ip: IpAddr,
    pub hub: IpAddr,
    /// None where UDP cannot be had, and TCP carries the call.
    pub socket: Option<UdpSocket>,
    pub local: SocketAddr,
}
impl Place {
    pub(super) async fn of(ws: &Hub) -> ResultWire<Self> {
        let tcp = ws.get_ref().get_ref();
        let ip = tcp.local_addr().map_err(|_| NETWORK)?.ip();
        let hub = tcp.peer_addr().map_err(|_| NETWORK)?.ip();
        let socket = match UdpSocket::bind((ip, 0)).await {
            Ok(s) => Some(s),
            Err(_) if ip.is_ipv4() => None,
            Err(_) => return Err(NETWORK),
        };
        let local = socket
            .as_ref()
            .map(UdpSocket::local_addr)
            .transpose()
            .map_err(|_| NETWORK)?
            .unwrap_or(SocketAddr::new(ip, 0));
        Ok(Self {
            ip,
            hub,
            socket,
            local,
        })
    }
}

#[test]
fn the_waits_are_the_webs() {
    let seconds = |tries, random| wait(tries, random).as_secs_f64() * 20.;
    let steps = [1., 2., 5., 10., 20., 30., 30.];
    for (tries, step) in steps.into_iter().enumerate() {
        assert!((seconds(tries, 0.) - step).abs() < 1e-3);
        assert!((seconds(tries, 1.) - step * 1.25).abs() < 1e-3);
    }
}
