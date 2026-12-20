//! Server voice and private calls. Each join owns an independent hub socket. Dropping the
//! future closes that seat, RTP transport, and both devices together.
pub mod board;
mod devices;
pub mod keys;
mod preferences;
mod video;
pub use devices::DeviceKind;
pub use video::Source;
mod audio;
pub use audio::memo;
mod directory;
mod peer;
pub(crate) mod sframe;
#[cfg(test)]
mod tests;
use super::{
    Channel, Event, INVALID, NETWORK, Output, ResultWire,
    http::Api,
    socket::{self, Hub},
};
use directory::Directory;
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
const MOVED: &str = "Moderator zmienił Twój kanał. Rozłączono głos. Wybierz kanał, aby dołączyć.";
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
    pub channel_id: String,
    pub sequence: i64,
    pub participants: Vec<Member>,
}
#[derive(Debug)]
pub enum Update {
    RoomClip(u64, String, Instant, Duration),
    Account(Box<board::Account>),
    BoardError(u64),
    Devices(u64, devices::Choices),
    Sources(u64, Vec<Track>),
    Picture(u64, Track, Vec<u8>),
    Preview(u64, u64, Vec<u8>),
    VideoError(u64, u64),
    Roster(Roster),
    Connected(u64),
    Failed(u64, &'static str),
}
#[derive(Clone, Debug)]
pub(super) struct Target {
    board: board::Controls,
    generation: u64,
    id: String,
    muted: bool,
    deaf: bool,
    gain: HashMap<String, u8>,
    direct: bool,
    encrypted: bool,
    peer_id: String,
    capture: Option<(Source, Arc<video::Permit>)>,
    watching: Option<Track>,
    video_epoch: u64,
    routes: devices::Routes,
}
type Receiver = watch::Receiver<Option<Target>>;
#[derive(Debug)]
pub struct Controller {
    pub keys: keys::Bindings,
    opened_mic: bool,
    board: board::Controls,
    board_next: Option<Instant>,
    playing: Vec<(String, Instant, Duration)>,
    pub save_notice: &'static str,
    choices: Option<devices::Choices>,
    probe: Option<audio::probe::Probe>,
    scan: Option<std::thread::JoinHandle<devices::Choices>>,
    screens: Vec<video::Screen>,
    share_audio: bool,
    pub sources: Vec<Track>,
    pub picture: Option<Vec<u8>>,
    pub preview: Option<Vec<u8>>,
    tx: watch::Sender<Option<Target>>,
    pub rooms: Vec<Channel>,
    pub members: HashMap<String, Vec<Member>>,
    sequences: HashMap<String, i64>,
    generation: u64,
    pub current: Option<usize>,
    pub connected: bool,
    pub muted: bool,
    pub deaf: bool,
    gain: HashMap<String, u8>,
    direct: bool,
    encrypted: bool,
    peer_id: String,
    capture: Option<(Source, Arc<video::Permit>)>,
    watching: Option<Track>,
    video_epoch: u64,
    routes: devices::Routes,
}
pub(super) fn controller(
    rooms: Vec<Channel>,
    members: HashMap<String, Vec<Member>>,
) -> (Controller, Receiver) {
    let (mut ui, rx) = fresh_controller(rooms, members);
    ui.load_voice_settings();
    // Never start at full volume while account preferences are in flight.
    ui.board.volume = 0;
    (ui, rx)
}
fn fresh_controller(
    rooms: Vec<Channel>,
    members: HashMap<String, Vec<Member>>,
) -> (Controller, Receiver) {
    let (tx, rx) = watch::channel(None);
    (
        Controller {
            keys: Default::default(),
            opened_mic: false,
            board: Default::default(),
            board_next: None,
            playing: Vec::new(),
            tx,
            rooms,
            members,
            sequences: HashMap::new(),
            generation: 0,
            current: None,
            connected: false,
            muted: true,
            deaf: false,
            gain: HashMap::new(),
            direct: false,
            encrypted: false,
            peer_id: String::new(),
            sources: vec![],
            capture: None,
            watching: None,
            picture: None,
            preview: None,
            video_epoch: 0,
            routes: Default::default(),
            choices: None,
            save_notice: "",
            probe: None,
            scan: None,
            screens: Vec::new(),
            share_audio: false,
        },
        rx,
    )
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Track {
    pub user: String,
    pub stream: String,
    pub source: Source,
    mid: String,
}
impl Drop for Controller {
    fn drop(&mut self) {
        if let Some((_, permit)) = self.capture.take() {
            permit.stop();
        }
    }
}
impl Controller {
    pub fn source(&self) -> Option<Source> {
        self.capture.as_ref().map(|c| c.0)
    }
    pub fn watching(&self) -> Option<&Track> {
        self.watching.as_ref()
    }
    pub fn preview_only(&self) -> bool {
        self.capture
            .as_ref()
            .is_some_and(|(_, permit)| permit.local)
    }
    pub fn monitor(&mut self, open: bool) {
        self.routes.monitor = open;
        if !open {
            self.preview = None;
            if self.preview_only() {
                self.capture(None);
                return;
            }
        }
        self.send();
    }
    pub fn preview_camera(&mut self) {
        if self.connected && self.source().is_none() {
            self.routes.monitor = true;
            self.video_epoch += 1;
            self.capture = Some((Source::Camera, Arc::new(video::Permit::preview())));
            self.send();
        }
    }
    pub fn publish_camera(&mut self) {
        if self.preview_only() && self.preview.is_some() {
            self.capture(Some(Source::Camera));
        }
    }
    pub fn capture(&mut self, source: Option<Source>) {
        self.preview = None;
        if let Some((_, permit)) = self.capture.take() {
            permit.stop();
        }
        self.video_epoch += 1;
        if self.connected {
            let system =
                self.share_audio && self.can_share_audio() && source == Some(Source::Screen);
            self.capture = source.map(|s| (s, Arc::new(video::Permit::publish(system))));
        }
        self.cancel_share();
        self.send();
    }
    pub fn listening(&self) -> bool {
        self.routes.listen
    }
    pub fn toggle_screen_sound(&mut self) {
        if self
            .watching
            .as_ref()
            .is_some_and(|t| t.source == Source::Screen)
        {
            self.routes.listen = !self.routes.listen;
            self.send();
        }
    }
    pub fn watch(&mut self, track: Option<Track>) {
        self.routes.listen = false;
        self.watching = track.filter(|t| self.sources.contains(t));
        self.picture = None;
        self.video_epoch += 1;
        self.send();
    }
    pub fn next_stream(&mut self) {
        let index = self
            .watching
            .as_ref()
            .and_then(|t| self.sources.iter().position(|s| s == t))
            .map_or(0, |i| i + 1);
        self.watch(self.sources.get(index).cloned());
    }
    pub fn direct(&self) -> Option<&str> {
        self.direct.then(|| self.rooms.last().unwrap().id.as_str())
    }
    pub fn encrypted(&self) -> bool {
        self.encrypted
    }
    pub fn call(&mut self, channel_id: &str, name: &str, peer_id: &str, encrypted: bool) {
        self.select(None);
        self.current = Some(self.rooms.len());
        self.rooms.push(Channel {
            id: channel_id.into(),
            name: name.into(),
        });
        self.peer_id = peer_id.into();
        self.direct = true;
        self.encrypted = encrypted;
        self.send();
    }
    pub fn select(&mut self, room: Option<usize>) {
        self.stop_probe();
        if let Some((_, permit)) = self.capture.take() {
            permit.stop();
        }
        self.watching = None;
        self.preview = None;
        self.routes.monitor = false;
        self.routes.listen = false;
        self.sources.clear();
        self.share_audio = false;
        self.screens.clear();
        self.routes.screen = Default::default();
        self.picture = None;
        if self.direct {
            let removed = self.rooms.pop().unwrap();
            self.members.remove(&removed.id);
            self.sequences.remove(&removed.id);
            self.direct = false;
            self.encrypted = false;
        }
        self.generation += 1;
        self.playing.clear();
        self.opened_mic = false;
        self.board = board::Controls::fresh(self.board.volume, self.board.arrivals);
        self.current = room.filter(|i| *i < self.rooms.len());
        self.muted = true;
        self.deaf = false;
        self.connected = false;
        self.send();
    }
    pub fn push_to_talk(&self) -> bool {
        self.routes.ptt
    }
    pub fn toggle_talk_mode(&mut self) {
        self.routes.ptt = !self.routes.ptt;
        self.routes.input_epoch += 1;
        self.muted = true;
        self.send();
    }
    pub fn talk(&mut self, down: bool) {
        if self.connected && self.routes.ptt && !self.deaf && self.muted == down {
            self.routes.input_epoch += 1;
            self.muted = !down;
            self.send();
        }
    }
    /// The first unmute for each seat/input requires the visible microphone button.
    pub fn can_toggle_by_key(&self) -> bool {
        !self.muted || self.opened_mic
    }
    pub fn mute(&mut self) {
        if self.connected && !self.deaf && !(self.routes.ptt && self.muted) {
            self.routes.input_epoch += 1;
            self.muted = !self.muted;
            self.opened_mic |= !self.muted;
            self.send();
        }
    }
    pub fn deafen(&mut self) {
        if self.connected {
            self.deaf = !self.deaf;
            self.playing.clear();
            self.muted = true;
            self.send();
        }
    }
    pub fn level(&self, user: &str) -> u8 {
        self.gain.get(user).copied().unwrap_or(100)
    }
    pub fn cycle_level(&mut self, member: usize) {
        let Some(id) = self
            .current
            .and_then(|i| self.members.get(&self.rooms[i].id))
            .and_then(|people| people.get(member))
            .map(|m| m.user_id.clone())
        else {
            return;
        };
        let old = self.level(&id);
        if old == 0 {
            self.gain.remove(&id);
        } else {
            self.gain.insert(id, old - 25);
        }
        self.send();
    }
    fn send(&self) {
        let _ = self.tx.send(self.current.map(|i| Target {
            board: self.board.clone(),
            generation: self.generation,
            id: self.rooms[i].id.clone(),
            muted: self.muted,
            deaf: self.deaf,
            gain: self.gain.clone(),
            direct: self.direct,
            encrypted: self.encrypted,
            peer_id: self.peer_id.clone(),
            capture: self.capture.clone(),
            watching: self.watching.clone(),
            video_epoch: self.video_epoch,
            routes: self.routes.clone(),
        }));
    }
    pub fn update(&mut self, u: Update) -> Option<&'static str> {
        match u {
            Update::RoomClip(g, id, start, len)
                if g == self.generation && !self.deaf && self.board.volume > 0 =>
            {
                self.playing
                    .retain(|(sound, s, d)| *sound != id && s.elapsed() < *d);
                if self.playing.len() == 4 {
                    self.playing.remove(0);
                }
                self.playing.push((id, start, len));
            }
            Update::Account(account) => {
                self.talk(false);
                self.keys = account.keys;
                self.board_settings(account.volume, account.arrivals)
            }
            Update::BoardError(g) if g == self.generation => {
                return Some("Nie można odtworzyć dźwięku na kanale.");
            }
            Update::Devices(g, choices) if g == self.generation => self.choices = Some(choices),
            Update::Sources(g, sources) if g == self.generation => {
                self.sources = sources;
                if self
                    .watching
                    .as_ref()
                    .is_some_and(|t| !self.sources.contains(t))
                {
                    self.watch(None);
                }
            }
            Update::Preview(g, epoch, p)
                if g == self.generation
                    && epoch == self.video_epoch
                    && self.routes.monitor
                    && self.source() == Some(Source::Camera)
                    && p.len() == 960 * 540 * 4 =>
            {
                self.preview = Some(p)
            }
            Update::Picture(g, t, p)
                if g == self.generation && self.watching.as_ref() == Some(&t) =>
            {
                self.picture = Some(p)
            }
            Update::VideoError(g, epoch) if g == self.generation && self.video_epoch == epoch => {
                self.watch(None);
                self.capture(None);
                return Some(video::ERROR);
            }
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
type CallKeys = watch::Receiver<Option<std::sync::Weak<crate::e2ee::Epoch>>>;
pub(super) async fn serve(api: Arc<Api>, rx: Receiver, out: &Output, keys: CallKeys) {
    let prefs = async {
        let account = board::Account::load(&api).await;
        out.emit(Event::Voice(Update::Account(Box::new(account))))
            .await;
    };
    tokio::join!(prefs, run_calls(api.clone(), rx, out, keys));
}
async fn run_calls(api: Arc<Api>, mut rx: Receiver, out: &Output, mut keys: CallKeys) {
    loop {
        let next = rx.borrow_and_update().clone();
        let Some(target) = next else {
            if rx.changed().await.is_err() {
                break;
            }
            continue;
        };
        let generation = target.generation;
        let epoch = if target.direct {
            keys.borrow_and_update()
                .as_ref()
                .and_then(std::sync::Weak::upgrade)
        } else {
            None
        };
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
            result=async{
                tokio::select!{
                    biased;
                    _=keys.changed(), if target.encrypted=>Err(LOST),
                    value=join(&api,&target,&mut settings,out,epoch)=>value,
                }
            }=> {
                out.emit(Event::Voice(Update::Failed(generation,result.err().unwrap_or(LOST)))).await;
                // Late mute or gain changes for the old seat must never restart it.
                if rx.wait_for(|next| next.as_ref().is_none_or(|t|t.generation!=generation)).await.is_err(){break}
            }
        }
    }
    std::future::pending::<()>().await
}
struct Link {
    board: board::Stage,
    api: Api,
    deaf: bool,
    epoch_id: Option<String>,
    ws: Hub,
    direct: bool,
    encrypted: bool,
    server: String,
    directory: Directory,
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
                    if v["type"] == "event" {
                        let name = v["name"].as_str();
                        // This socket can receive revocation while chat is
                        // blocked on HTTP. Stop media before any revalidation.
                        if name == Some("SessionEnded")
                            || (self.direct
                                && self.encrypted
                                && name == Some("EncryptionAccountChanged"))
                            || (matches!(
                                name,
                                Some(
                                    "ServerAccessRevoked"
                                        | "PermissionsChanged"
                                        | "ChannelAccessChanged"
                                )
                            ) && v["data"]
                                .get("serverId")
                                .is_none_or(|id| id == &self.server))
                        {
                            return Err(LOST);
                        }
                        // A moderator moves the seat on the server. Drop the dedicated
                        // connection and its devices without following the destination.
                        if v["name"] == "VoiceChannelMoved"
                            && v["data"]["fromChannelId"] == self.channel
                        {
                            return Err(MOVED);
                        }
                        if v["data"]["channelId"] == self.channel {
                            let paired = self.directory.paired();
                            let ready = self.directory.ready();
                            self.directory.receive(&v)?;
                            if self.direct
                                && (name == Some("DirectCallDeclined")
                                    || paired && !self.directory.paired()
                                    || ready && !self.directory.ready()
                                    || self.directory.mismatch())
                            {
                                return Err(LOST);
                            }
                        }
                        if self.direct
                            && matches!(
                                name,
                                Some(
                                    "DirectEncryptionChanged"
                                        | "DirectEncryptionKeysChanged"
                                        | "DirectEncryptionEpochCreated"
                                )
                            )
                            && v["data"]["conversationId"] == self.channel
                            && !self.epoch_id.as_deref().is_some_and(|id| {
                                crate::e2ee::echoes_epoch(name.unwrap_or_default(), &v["data"], id)
                            })
                        {
                            return Err("Zmiana szyfrowania zakończyła rozmowę.");
                        }
                    }
                    if !self.direct
                        && !self.deaf
                        && v["type"] == "event"
                        && v["data"]["channelId"] == self.channel
                        && matches!(
                            v["name"].as_str(),
                            Some("SoundboardPlayed" | "JoinSoundPlayed")
                        )
                    {
                        self.board
                            .event(&self.api, &v["data"], v["name"] == "JoinSoundPlayed");
                    }
                    if self.board.response(&v) {
                        return Ok(v);
                    }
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
        let mut data = json!({"channelId":self.channel,"kind":kind,"protocolVersion":1,"payload":payload.to_string()});
        let method = if kind == "state" {
            "SendVoiceSignal"
        } else {
            data["sessionId"] = Value::String(self.session.clone());
            "SendMediaSignal"
        };
        self.call(method, json!([data])).await
    }
    async fn state(
        &mut self,
        muted: bool,
        source: Option<Source>,
        watching: Option<&Track>,
    ) -> ResultWire<()> {
        let mut state = json!({"muted":muted,"cameraStreamId":source.filter(|s|*s==Source::Camera).map(Source::stream),"screenStreamId":source.filter(|s|*s==Source::Screen).map(Source::stream),"encrypted":self.encrypted});
        if let Some(track) = watching.filter(|t| t.source == Source::Screen) {
            state["watching"] = json!({"userId":track.user,"streamId":track.stream});
        }
        self.signal("state", state).await
    }
}
async fn join(
    api: &Api,
    target: &Target,
    settings: &mut Receiver,
    out: &Output,
    epoch: Option<Arc<crate::e2ee::Epoch>>,
) -> ResultWire<()> {
    let (mut link, crypto) = timeout(Duration::from_secs(20), async {
        let mut link = Link {
            api: api.clone(),
            board: Default::default(),
            deaf: target.deaf,
            epoch_id: epoch.as_ref().map(|e| e.id().to_owned()),
            ws: socket::open(api).await?,
            direct: target.direct,
            encrypted: target.encrypted,
            server: api.server.clone(),
            directory: Directory::new(target.peer_id.clone(), target.encrypted),
            channel: target.id.clone(),
            session: String::new(),
            id: 0,
        };
        if link.read().await?["type"] != "ready" {
            return Err(INVALID);
        }
        let crypto = match (target.direct, target.encrypted, epoch) {
            (true, true, Some(epoch)) => Some(epoch.call(api, &target.id, &target.peer_id).await?),
            (true, false, None) => {
                crate::social::plain_call(api, &target.id, &target.peer_id).await?;
                None
            }
            (false, false, _) => None,
            _ => return Err(CONNECT),
        };
        if let Some(session) = &crypto {
            link.directory.local_id = Some(session.local_id.clone());
        }
        if !target.direct {
            link.board.apply(&target.board, target.deaf);
            let before = board::now_ms();
            link.call("GetRtcClock", json!([])).await?;
            loop {
                let f = link.read().await?;
                if f["type"] == "result" && f["id"] == link.id {
                    if let Some(now) = f["value"].as_i64() {
                        link.board.clock(now, before)
                    }
                    break;
                }
            }
        }
        link.invoke("JoinVoice").await?;
        link.session = link.invoke("OpenMediaSession").await?["sessionId"]
            .as_str()
            .ok_or(INVALID)?
            .to_string();
        link.directory.joined = false;
        link.state(true, None, None).await?;
        Ok((link, crypto))
    })
    .await
    .map_err(|_| CONNECT)??;
    peer::run(&mut link, target, settings, out, crypto).await
}

/// Detached view data for UI tests and snapshot export. No worker or hardware.
#[cfg(feature = "fixtures")]
pub fn fixture() -> Controller {
    let channels = ["Przy ognisku", "Planowanie"]
        .into_iter()
        .map(|name| Channel {
            id: name.into(),
            name: name.into(),
        })
        .collect();
    let members = ["Mira Lis", "Norbert Rak", "Stefan Król"]
        .into_iter()
        .map(|name| Member {
            user_id: name.into(),
            display_name: name.into(),
            muted: name == "Stefan Król",
        })
        .collect();
    fresh_controller(channels, HashMap::from([("Przy ognisku".into(), members)])).0
}
