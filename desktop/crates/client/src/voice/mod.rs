//! Server voice and private calls. Each join owns an independent hub socket. Dropping the
//! future closes that seat, RTP transport, and both devices together.
pub mod board;
pub mod check;
mod devices;
mod fx;
pub mod keys;
mod link;
pub mod outside;
mod people;
pub(crate) mod preferences;
pub mod problem;
mod settings;
mod stage;
mod talk;
mod told;
mod video;
pub use devices::{DeviceKind, Fallback};
pub use fx::Fx;
pub use link::Quality;
pub use settings::{Dial, Switch};
pub use stage::Tile;
pub use video::{Colours, Matrix, Picture, Source};
mod arrivals;
mod audio;
pub use audio::level;
mod cameras;
pub use audio::memo;
pub use audio::player;
pub use audio::tap;
pub use cameras::{Cameras, Shot, Showcase};
pub(crate) use video::first_ffmpeg;
pub use video::{clip, input, profile};
mod directory;
mod media;
mod outbox;
mod peer;
#[cfg(any(target_os = "macos", test))]
mod permission;
mod reseat;
pub(crate) mod sframe;
#[cfg(test)]
mod tests;
mod thread;
#[cfg(target_os = "macos")]
mod timers;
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
pub use thread::VoiceThread;
use tokio::{sync::watch, time::timeout};
use tokio_tungstenite::tungstenite::Message;
const DEVICE: &str = "Urządzenie audio jest niedostępne. Sprawdź uprawnienia i ustawienia systemu.";
/// The system keeps the microphone from the app. The web's voiceError.micDenied
/// sends the person to the browser's settings, this to the system's.
const DENIED: &str = "Dostęp do mikrofonu został zablokowany. Zezwól na niego w ustawieniach systemu i spróbuj ponownie.";
/// The room a moderator moved the seat to would not have the call
/// (voiceClient.moveFailed).
const UNFOLLOWED: &str = "Nie udało się przełączyć kanału głosowego. Dołącz ponownie.";
const LOST: &str = "Połączenie głosowe zostało zakończone.";
const CONNECT: &str = "Nie udało się połączyć z kanałem głosowym.";
const REPLACED: &str = "Rozmowa została przeniesiona do innej karty lub urządzenia.";
const KICKED: &str = "Moderator rozłączył Cię z kanału głosowego.";
const REVOKED: &str = "Nie masz już dostępu do tego kanału głosowego.";
const ENCRYPTION: &str = "Zmiana szyfrowania zakończyła rozmowę.";

/// Someone seated in a voice room, as the server lists them in the
/// bootstrap and in `VoiceParticipantChanged`.
#[derive(Debug, Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct Member {
    pub user_id: String,
    pub display_name: String,
    pub muted: bool,
    /// A bot seat identified by the server, carrying program audio.
    #[serde(default)]
    pub bot: bool,
    /// They share a screen, by their own state; the rail marks them live.
    #[serde(default)]
    pub sharing: bool,
    /// Their camera is on, by their own state.
    #[serde(default)]
    pub camera: bool,
}
#[derive(Debug, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Roster {
    pub channel_id: String,
    pub sequence: i64,
    pub participants: Vec<Member>,
}
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct Activity {
    /// Names its picture. An older server leaves it out.
    #[serde(default)]
    pub install: String,
    pub name: String,
    pub participants: Vec<String>,
}
#[derive(Debug)]
pub enum Update {
    Activity(u64, Option<Activity>),
    RoomClip(u64, String, Instant, Duration),
    /// Somebody plays a clip for the room.
    RoomPlay(u64, board::Play),
    Account(Box<board::Account>),
    /// The account did not take the sensitivity, and holds this one.
    Sensitivity(u8),
    BoardError(u64),
    Sources(u64, Vec<Track>),
    Streams(u64, Streams),
    /// A track's newest picture, at the stream's own size.
    Picture(u64, Track, Arc<Picture>),
    Preview(u64, u64, Arc<Picture>),
    /// Your own shared screen as the others see it, for its tile.
    SharePreview(u64, u64, Arc<Picture>),
    /// The camera asked for gives pictures.
    CameraOpen(u64, u64),
    /// The camera chosen while another was on took its place, or why it did
    /// not and the other goes on.
    CameraChanged(u64, u64, Result<(), &'static str>),
    /// The camera or share stopped, and why.
    VideoError(u64, u64, Source, &'static str),
    /// The system ended a capture, as a cancelled screen picker does.
    VideoEnded(u64, u64, Source),
    Speakers(u64, Vec<String>),
    /// Round trip in milliseconds, and how much of what this side sends is
    /// lost, as a fraction.
    Link(u64, Option<u32>, f32),
    /// Whether the connection of a call that was up is broken, until it or
    /// the one that replaces it works.
    Unsteady(u64, bool),
    Roster(Roster),
    /// Whether a call that is about to begin waits for its microphone.
    Opening(u64, bool),
    Connected(u64),
    /// A moderator moved the seat to this room, and the call goes there.
    Moved(u64, String),
    /// The call lost its connection to the hub and is on its way back to
    /// its seat, or has it again.
    Reconnecting(u64, bool),
    /// The hub answers again and refused the seat. The call stays, and you
    /// can join again.
    RejoinFailed(u64),
    /// The hub would not pass on how this side stands. The call goes on.
    SignalFailed(u64),
    /// The call gave up replacing its lost media session, as the web's
    /// after three in a row; the seat stays until you join again.
    MediaLost(u64),
    /// Whether the sound of somebody who should be heard is not arriving.
    Unheard(u64, bool),
    /// The plain call followed its conversation into encryption.
    Encrypted(u64),
    /// The call opened another device than the one chosen, or none.
    Device(u64, DeviceKind, Fallback),
    Failed(u64, &'static str),
}
/// What of a person's reaches this side of an encrypted call and does not
/// open here.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sealed {
    pub audio: bool,
    pub video: bool,
}
/// What is known of the sound and the pictures this side receives.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Streams {
    /// Pictures it holds back while this side's downlink has no room.
    pub held: Vec<Track>,
    /// People whose shared screen carries sound.
    pub sounding: Vec<String>,
    /// People whose sound or picture does not open.
    pub sealed: std::collections::BTreeMap<String, Sealed>,
    /// Who watches a shared screen, by its owner; your own choice is not
    /// among them.
    pub watchers: std::collections::BTreeMap<String, Vec<String>>,
}
#[derive(Clone, Debug)]
pub(super) struct Target {
    /// The account's id, so the call's sounds tell your arrival from others'.
    me: String,
    /// The latest sounds asked for, each with its number; the call plays
    /// those it has not played yet.
    fx: Vec<(u64, Fx)>,
    wanted: Vec<Track>,
    large: bool,
    board: board::Controls,
    generation: u64,
    id: String,
    muted: bool,
    /// The talk key is down.
    held: bool,
    /// The talk key was let go without the tail a release keeps.
    cut: bool,
    deaf: bool,
    /// How each person with a preference sounds to you.
    people: HashMap<String, people::Preference>,
    direct: bool,
    encrypted: bool,
    repairs: u64,
    peer_id: String,
    capture: Option<Arc<video::Permit>>,
    sharing: Option<Arc<video::Permit>>,
    share_epoch: u64,
    /// Decode your own share for its tile.
    share_monitor: bool,
    watching: Option<Track>,
    focus: Option<Track>,
    video_epoch: u64,
    routes: devices::Routes,
    /// An activity hears the microphone's level.
    meter: Option<Arc<level::Meter>>,
    /// An activity shows people's cameras.
    cameras: Vec<cameras::Order>,
}
type Receiver = watch::Receiver<Option<Target>>;
#[derive(Debug)]
pub struct Controller {
    pub activity: Option<Activity>,
    pub keys: keys::Bindings,
    me: String,
    fx: std::collections::VecDeque<(u64, Fx)>,
    fx_seq: u64,
    /// Your own leave, playing once the call is gone.
    chime: Option<audio::memo::Playback>,
    /// What last went wrong, until the next join or a retry clears it.
    pub problem: Option<problem::Problem>,
    /// The microphone and the speaker, where the call goes without.
    lacks: [Option<devices::Lack>; 2],
    /// The current seat's media link.
    link: link::Link,
    /// What the log gets of the calls.
    told: told::Told,
    unsteady: bool,
    /// The call gave up its media session; see [Update::MediaLost].
    media_lost: bool,
    /// See [Update::Opening].
    opening: bool,
    /// The call is on its way back to its seat.
    reconnecting: bool,
    /// Somebody's sound is not arriving.
    unheard: bool,
    /// The talk key is down.
    pub held: bool,
    cut: bool,
    /// The keys outside the app's windows.
    outside: outside::Outside,
    board: board::Controls,
    /// The soundboard's level as set; `board` starts silent until it is known.
    board_level: u8,
    board_next: Option<Instant>,
    playing: Vec<(String, Instant, Duration)>,
    plays: Vec<board::Play>,
    choices: Option<devices::Choices>,
    /// What the chosen devices are shown as, where that is not their name.
    labels: [Option<String>; 3],
    /// The microphone's level for an activity, and the microphone open for
    /// it while there is no call.
    meter: Option<Arc<level::Meter>>,
    gauge: Option<level::Gauge>,
    /// What each activity wants of the cameras.
    cameras: Vec<cameras::Order>,
    checks: check::Checks,
    screens: Vec<video::Screen>,
    share_audio: bool,
    pub sources: Vec<Track>,
    streams: Streams,
    stage: stage::Stage,
    /// The strip of people under a focus is hidden, on this device.
    strip_hidden: bool,
    pub preview: Option<Arc<Picture>>,
    /// Your own share's latest picture, and whether you hid it.
    share_picture: Option<Arc<Picture>>,
    share_hidden: bool,
    tx: watch::Sender<Option<Target>>,
    pub rooms: Vec<Channel>,
    pub members: HashMap<String, Vec<Member>>,
    sequences: HashMap<String, i64>,
    generation: u64,
    pub current: Option<usize>,
    pub connected: bool,
    pub muted: bool,
    pub deaf: bool,
    /// How each other person sounds to you, kept per account.
    people: people::People,
    direct: bool,
    encrypted: bool,
    /// How often a call that stands was asked to make its connection anew.
    repairs: u64,
    peer_id: String,
    capture: Option<Arc<video::Permit>>,
    /// The camera has yet to give its first picture.
    camera_opens: bool,
    sharing: Option<Arc<video::Permit>>,
    share_epoch: u64,
    watching: Option<Track>,
    video_epoch: u64,
    routes: devices::Routes,
    /// Where the voice keeps its files; none for a detached controller.
    file: Option<std::path::PathBuf>,
    keeper: Arc<preferences::Keeper>,
}
/// The voice for `owner`, and what its thread serves it with.
pub(super) fn controller(
    rooms: Vec<Channel>,
    members: HashMap<String, Vec<Member>>,
    owner: &str,
) -> (Controller, (Receiver, Arc<preferences::Keeper>)) {
    let (mut ui, rx) = fresh_controller(rooms, members);
    ui.file = preferences::location();
    let keeper = preferences::Keeper::of(ui.file.as_deref(), owner);
    ui.kept_by(keeper.clone());
    audio::tap::choose_speaker(ui.routes.selected[1].as_deref());
    ui.load_stage_memory();
    (ui, (rx, keeper))
}
fn fresh_controller(
    rooms: Vec<Channel>,
    members: HashMap<String, Vec<Member>>,
) -> (Controller, Receiver) {
    let (tx, rx) = watch::channel(None);
    (
        Controller {
            keys: Default::default(),
            me: String::new(),
            fx: Default::default(),
            fx_seq: 0,
            chime: None,
            problem: None,
            lacks: [None; 2],
            link: Default::default(),
            told: Default::default(),
            unsteady: false,
            media_lost: false,
            opening: false,
            reconnecting: false,
            unheard: false,
            held: false,
            cut: false,
            outside: Default::default(),
            activity: None,
            board: Default::default(),
            board_level: 100,
            board_next: None,
            playing: Vec::new(),
            plays: Vec::new(),
            tx,
            rooms,
            members,
            sequences: HashMap::new(),
            generation: 0,
            current: None,
            connected: false,
            muted: false,
            deaf: false,
            people: Default::default(),
            direct: false,
            encrypted: false,
            repairs: 0,
            peer_id: String::new(),
            sources: vec![],
            streams: Default::default(),
            capture: None,
            camera_opens: false,
            watching: None,
            stage: Default::default(),
            strip_hidden: false,
            sharing: None,
            share_epoch: 0,
            preview: None,
            share_picture: None,
            share_hidden: false,
            video_epoch: 0,
            routes: Default::default(),
            file: None,
            keeper: Default::default(),
            choices: None,
            labels: Default::default(),
            meter: None,
            gauge: None,
            cameras: vec![],
            checks: Default::default(),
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
impl Track {
    /// The same picture, whatever section of a media session carries it.
    fn same(&self, other: &Track) -> bool {
        self.user == other.user && self.stream == other.stream && self.source == other.source
    }
}
impl Drop for Controller {
    fn drop(&mut self) {
        for permit in [self.capture.take(), self.sharing.take()]
            .into_iter()
            .flatten()
        {
            permit.stop();
        }
        self.keeper.write();
    }
}
impl Controller {
    pub fn source(&self) -> Option<Source> {
        if self.sharing() {
            Some(Source::Screen)
        } else {
            self.capture.as_ref().map(|_| Source::Camera)
        }
    }
    pub fn watching(&self) -> Option<&Track> {
        self.watching.as_ref()
    }
    pub fn monitor(&mut self, open: bool) {
        self.routes.monitor = open;
        if !open {
            self.stage = Default::default();
            self.watching = None;
            self.routes.listen = false;
            self.preview = None;
            self.share_picture = None;
        }
        self.send();
    }
    /// The camera's button and key, as the web's `toggleCamera`: it is on for
    /// everybody as soon as it opens, or off. One that is opening waits.
    pub fn toggle_camera(&mut self) {
        if self.camera() {
            self.stop(Source::Camera)
        } else if self.camera_supported() && !self.camera_pending() {
            self.capture(Some(Source::Camera))
        }
    }
    /// Your camera is on.
    pub fn camera(&self) -> bool {
        self.capture.is_some() && !self.camera_opens
    }
    /// The others see you: your camera is on, or an activity of the call has
    /// it.
    pub fn seen(&self) -> bool {
        let given = |order: &cameras::Order| order.want.sending && order.want.lease.is_some();
        self.camera() || self.cameras.iter().any(given)
    }
    /// Ends all that they see of you: the camera, an activity's too, and the
    /// screen.
    pub fn show_nothing(&mut self) {
        self.camera_off();
        self.capture(None)
    }
    /// Your camera was asked for and has given no picture yet.
    pub fn camera_pending(&self) -> bool {
        self.capture.is_some() && self.camera_opens
    }
    /// Whether the app can open a camera on this system.
    pub fn camera_supported(&self) -> bool {
        cfg!(any(windows, target_os = "linux", target_os = "macos")) || self.tx.is_closed()
    }
    pub fn sharing(&self) -> bool {
        self.sharing.is_some()
    }
    /// Your own share's tile shows it, as the others see it, unless hidden.
    /// Hiding stops decoding it; the others still see the screen.
    pub fn hide_share_preview(&mut self, hidden: bool) {
        self.share_hidden = hidden;
        if hidden {
            self.share_picture = None;
        }
        self.send_stage();
    }
    pub fn share_preview_hidden(&self) -> bool {
        self.share_hidden
    }
    fn revoke(&mut self, kind: Source) {
        let permit = match kind {
            Source::Camera => {
                self.preview = None;
                self.video_epoch += 1;
                self.capture.take()
            }
            Source::Screen => {
                self.share_picture = None;
                self.share_epoch += 1;
                self.sharing.take()
            }
        };
        if let Some(p) = permit {
            p.stop()
        }
    }
    pub fn stop(&mut self, kind: Source) {
        if kind == Source::Camera && self.camera() {
            self.camera_off();
        }
        self.revoke(kind);
        if kind == Source::Screen {
            self.cancel_share()
        }
        self.send_stage();
    }
    pub fn capture(&mut self, source: Option<Source>) {
        match source {
            // Asked for while the call connects, it opens once the call is up.
            Some(Source::Camera) if self.current.is_some() => {
                self.revoke(Source::Camera);
                self.solved(problem::Kind::Camera);
                self.checks.lend_camera();
                self.capture = Some(Arc::new(video::Permit::publish(false)));
                // A detached controller opens none and has it on at once.
                self.camera_opens = !self.tx.is_closed();
                return self.send_stage();
            }
            Some(Source::Screen) if self.current.is_some() && !self.sharing() => {
                let system = self.shares_audio();
                self.share_epoch += 1;
                self.solved(problem::Kind::Screen);
                self.sharing = Some(Arc::new(video::Permit::publish(system)));
            }
            None => {
                self.revoke(Source::Screen);
                self.revoke(Source::Camera);
            }
            _ => return,
        }
        self.cancel_share();
        self.send_stage();
    }
    /// The watched screen's sound plays, as it does while it is watched.
    pub fn listening(&self) -> bool {
        self.routes.listen
    }
    pub fn direct(&self) -> Option<&str> {
        self.direct.then(|| self.rooms.last().unwrap().id.as_str())
    }
    pub fn encrypted(&self) -> bool {
        self.encrypted
    }
    /// The other person in a direct call.
    pub fn peer(&self) -> Option<&str> {
        self.direct.then_some(self.peer_id.as_str())
    }
    pub fn call(&mut self, channel_id: &str, name: &str, peer_id: &str, encrypted: bool) {
        // From one call straight into another: no leave sound, as on the web.
        self.reset(None);
        self.problem = None;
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
    /// What protects `conversation` changed: an encrypted call in it ends,
    /// and never goes on plain. Its switch alone is no such change, as on
    /// the web (callCrypto.ts 13–14): switched off, an encrypted call goes on
    /// with the keys it has, and switched on, a plain one takes the
    /// conversation's keys itself where it can (`Update::Encrypted`).
    pub fn protection_changed(&mut self, conversation: &str) {
        if self.encrypted && self.direct() == Some(conversation) {
            self.select(None)
        }
    }
    /// Joins a room, or with nothing leaves the call. Only leaving lifts a
    /// deafening, as the web's hang-up does (VoiceProvider.tsx `leave`): it
    /// stays through a change of rooms and an end that was not yours.
    pub fn select(&mut self, room: Option<usize>) {
        let leaving = self.current.is_some() && room.is_none();
        self.deaf &= !leaving;
        self.reset(room);
        if leaving {
            self.farewell()
        }
    }
    /// Leaving sounds once the call is gone, on the speaker that messages'
    /// sounds share.
    fn farewell(&mut self) {
        if self.board.arrivals {
            self.chime = self.play_fx(Fx::Leave).ok();
        }
    }
    fn reset(&mut self, room: Option<usize>) {
        self.end_checks();
        (self.problem, self.lacks) = (None, [None; 2]);
        for permit in [self.capture.take(), self.sharing.take()]
            .into_iter()
            .flatten()
        {
            permit.stop();
        }
        self.watching = None;
        self.preview = None;
        self.share_picture = None;
        self.share_hidden = false;
        self.routes.monitor = false;
        self.routes.listen = false;
        self.sources.clear();
        self.streams = Default::default();
        self.screens.clear();
        self.routes.screen = Default::default();
        // You are the same person in the next call: the room may list you
        // before its view is opened, and would have you twice.
        self.stage = stage::Stage::of(self.stage.take_me());
        if self.direct {
            let removed = self.rooms.pop().unwrap();
            self.members.remove(&removed.id);
            self.sequences.remove(&removed.id);
            self.direct = false;
            self.encrypted = false;
        }
        self.generation += 1;
        self.link = Default::default();
        self.unsteady = false;
        self.media_lost = false;
        self.opening = false;
        self.reconnecting = false;
        self.unheard = false;
        self.activity = None;
        self.playing.clear();
        self.plays.clear();
        self.fx.clear();
        self.release_key();
        self.board = board::Controls::fresh(self.board.volume, self.board.arrivals);
        self.current = room.filter(|i| *i < self.rooms.len());
        // As on the web, every call begins with the microphone open
        // (IDLE_VOICE_STATE): the way of opening it that was chosen says when
        // it sends, and a mute goes with the call it was made in.
        self.muted = false;
        self.connected = false;
        self.send();
    }
    pub fn push_to_talk(&self) -> bool {
        self.routes.ptt
    }
    /// Changes how the microphone opens, and nothing of the mute, as on the
    /// web.
    pub fn toggle_talk_mode(&mut self) {
        self.routes.ptt = !self.routes.ptt;
        self.routes.input_epoch += 1;
        self.release_key();
        self.send();
    }
    /// Push to talk lets the microphone through: its key is down.
    pub fn talking(&self) -> bool {
        self.routes.ptt && self.held && !self.silent()
    }
    /// The talk key as a seat or a mode starts with it.
    fn release_key(&mut self) {
        (self.held, self.cut) = (false, false);
    }
    /// The talk key went down or came up, from the moment you join: unless a
    /// mute keeps it shut, a press opens the gate, as on the web, and a
    /// release keeps it open for the tail.
    pub fn talk(&mut self, down: bool) {
        if self.current.is_some() && self.routes.ptt && self.held != down {
            self.held = down;
            self.cut = false;
            self.send();
        }
    }
    /// Lets go of the talk key at once, without the tail: the window lost
    /// the keyboard, or a menu took it.
    pub fn stop_talking(&mut self) {
        if self.current.is_some() && self.routes.ptt && (self.held || !self.cut) {
            (self.held, self.cut) = (false, true);
            self.send();
        }
    }
    /// The microphone's mute, in push to talk as well, where the key opens
    /// nothing while it is on. Like the sound's it answers from the moment you
    /// join, as on the web, and the call comes up with what was chosen.
    pub fn mute(&mut self) {
        if self.current.is_some() {
            self.routes.input_epoch += 1;
            self.muted = !self.muted;
            if self.muted {
                self.hush(DeviceKind::Microphone);
                self.sound(Fx::Mute);
            } else if self.without_mic().is_none() {
                // Without one you are heard, and it sounds, once one opens.
                self.sound(Fx::Unmute);
            }
            self.send();
        }
    }
    /// Silences what you hear, and that alone: the microphone goes on as it
    /// was, as on the web.
    pub fn deafen(&mut self) {
        if self.current.is_some() {
            self.deaf = !self.deaf;
            self.playing.clear();
            if self.deaf {
                self.hush(DeviceKind::Speaker);
            }
            self.sound(if self.deaf { Fx::Mute } else { Fx::Unmute });
            self.send();
        }
    }
    /// The seat in use, as a failure's way back to it.
    fn seat(&self) -> Option<problem::Seat> {
        let room = &self.rooms[self.current?];
        Some(if self.direct {
            problem::Seat::Direct {
                id: room.id.clone(),
                name: room.name.clone(),
                peer: self.peer_id.clone(),
                encrypted: self.encrypted,
            }
        } else {
            problem::Seat::Room(room.id.clone())
        })
    }
    /// The notice's Reconnect. A call that stands is repaired in its seat, as
    /// the web's `reconnect` (webrtc.ts) does, and nobody sees you leave: only
    /// its media session is new, while the mute, the devices and the keys
    /// stay as they are. One a failure ended is joined again, as any call.
    pub fn rejoin(&mut self) {
        match self.problem.as_ref().and_then(|p| p.seat.clone()) {
            Some(_) if self.current.is_some() => {
                self.settled();
                self.media_lost = false;
                self.repairs += 1;
                self.send();
            }
            Some(problem::Seat::Room(id)) => {
                let room = self.rooms.iter().position(|r| r.id == id);
                if room.is_some() {
                    self.select(room)
                }
            }
            Some(problem::Seat::Direct {
                id,
                name,
                peer,
                encrypted,
            }) => self.call(&id, &name, &peer, encrypted),
            None => {}
        }
    }
    /// Somebody's sound is not arriving, whether or not the notice says so.
    pub fn unheard(&self) -> bool {
        self.unheard
    }
    fn solved(&mut self, kind: problem::Kind) {
        if self.problem.as_ref().is_some_and(|p| p.kind == kind) {
            self.settled()
        }
    }
    /// A toggle's sound for the call to play; the next `send` carries it.
    /// Push to talk changes the microphone without one, as on the web. A
    /// call that is not up yet would play it late, so it plays beside it.
    fn sound(&mut self, fx: Fx) {
        if !self.connected {
            self.chime = self.play_fx(fx).ok();
            return;
        }
        self.fx_seq += 1;
        if self.fx.len() == 4 {
            self.fx.pop_front();
        }
        self.fx.push_back((self.fx_seq, fx));
    }
    /// The last round trip in milliseconds and loss fraction, if measured.
    pub fn link_reading(&self) -> Option<(f32, f32)> {
        self.link.reading()
    }
    /// Whether the call's connection broke and does not work again yet.
    pub fn unsteady(&self) -> bool {
        self.unsteady
    }
    /// Whether the call's connection is up.
    pub fn stands(&self) -> bool {
        self.connected && !self.unsteady && !self.media_lost
    }
    /// Whether the seat stands without sound, until the call is joined again.
    pub fn media_lost(&self) -> bool {
        self.media_lost
    }
    /// Whether the call has yet to begin and waits for the system to open the
    /// microphone.
    pub fn waits_for_microphone(&self) -> bool {
        self.opening
    }
    /// Whether the call lost its connection to the hub and has no seat yet.
    /// What the media server still sends goes on meanwhile.
    pub fn reconnecting(&self) -> bool {
        self.reconnecting
    }
    /// Who sits in each room, as the server just listed them. Lists that
    /// follow count from its own start, which may be a new one.
    /// A private call is in no list of the server's, and keeps its people.
    pub fn seat_lists(&mut self, mut members: HashMap<String, Vec<Member>>) {
        if let Some(call) = self.direct().map(str::to_owned)
            && let Some(people) = self.members.remove(&call)
        {
            members.insert(call, people);
        }
        self.members = members;
        self.sequences.clear();
    }
    /// Classified like the web client's link quality, from readings every two seconds.
    pub fn link_quality(&self) -> Quality {
        if self.connected {
            self.link.quality()
        } else {
            Quality::Unknown
        }
    }
    pub fn level(&self, user: &str) -> u8 {
        self.people.get(user).volume
    }
    pub fn screen_level(&self, user: &str) -> u8 {
        self.people.get(user).screen_volume
    }
    pub fn set_screen_level(&mut self, user: &str, level: u8) -> bool {
        self.set_person(user, |p| p.screen_volume = level.min(200) / 5 * 5)
    }
    /// Whether a noise gate mutes someone's voice between words for you.
    pub fn gated(&self, user: &str) -> bool {
        self.people.get(user).gated
    }
    /// Whether someone's voice runs through a suppressor on your side.
    pub fn suppressed(&self, user: &str) -> bool {
        self.people.get(user).suppressed
    }
    /// Receiver level for a remote person in the current call, 0 to 200 percent.
    pub fn set_level(&mut self, user: &str, level: u8) -> bool {
        let volume = level.min(200) / 5 * 5;
        self.set_person(user, |p| p.volume = volume)
    }
    /// The web's per-person gate, for someone in the current call.
    pub fn set_gate(&mut self, user: &str, on: bool) -> bool {
        self.set_person(user, |p| p.gated = on)
    }
    /// The web's per-person suppression, for someone in the current call.
    pub fn set_suppression(&mut self, user: &str, on: bool) -> bool {
        self.set_person(user, |p| p.suppressed = on)
    }
    fn set_person(&mut self, user: &str, change: impl FnOnce(&mut people::Preference)) -> bool {
        if !self.participants().iter().any(|m| m.user_id == user) {
            return false;
        }
        let mut preference = self.people.get(user);
        change(&mut preference);
        if self.people.set(user, preference) {
            self.send();
        }
        true
    }
    fn send(&mut self) {
        // Sound beside the call plays on the speaker chosen for it; a
        // detached controller leaves that to the app's own.
        if !self.tx.is_closed() {
            audio::tap::choose_speaker(self.routes.selected[1].as_deref());
        }
        self.hold_camera();
        self.note_settings();
        self.checks.follow(&self.routes);
        let kind = match (self.direct, self.encrypted) {
            (false, _) => "a room",
            (true, false) => "a private call",
            (true, true) => "an encrypted private call",
        };
        self.told
            .seat(self.current.map(|_| (self.generation, kind)));
        let target = self.current.map(|i| Target {
            me: self.me.clone(),
            fx: self.fx.iter().copied().collect(),
            board: self.board.clone(),
            generation: self.generation,
            id: self.rooms[i].id.clone(),
            muted: self.muted,
            held: self.held,
            cut: self.cut,
            deaf: self.deaf,
            people: self.people.all(),
            direct: self.direct,
            encrypted: self.encrypted,
            repairs: self.repairs,
            peer_id: self.peer_id.clone(),
            capture: self.capture.clone(),
            sharing: self.sharing.clone(),
            share_epoch: self.share_epoch,
            share_monitor: self.sharing()
                && !self.share_hidden
                && self.routes.monitor
                && (!self.stage.hidden || self.pinned_own()),
            wanted: self.wanted(),
            large: self.focused().is_none() && self.tiles().len() <= 2,
            // With the stage out of sight its sound goes on; `wanted` lets
            // its picture rest.
            watching: self.watching.clone(),
            focus: if self.stage.hidden {
                self.pinned_remote().cloned()
            } else {
                self.focus_track()
            },
            video_epoch: self.video_epoch,
            routes: devices::Routes {
                monitor: self.sees_camera(),
                ..self.routes.clone()
            },
            meter: self.meter.clone(),
            cameras: self.cameras.clone(),
        });
        self.mute_level(target.as_ref());
        let _ = self.tx.send(target);
    }
    pub fn update(&mut self, u: Update) -> Option<&'static str> {
        self.told.hear(&u);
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
            Update::RoomPlay(g, play) if g == self.generation => self.play_told(play),
            Update::Account(account) => {
                self.stop_talking();
                self.me.clone_from(&account.me);
                let kept = self.file.as_deref();
                self.people
                    .open(kept.and_then(|f| people::location(f, &self.me)));
                let settings = self.keeper.arrived(&account);
                self.keys = account.keys;
                self.adopt(settings);
                self.set_board_arrivals(account.arrivals)
            }
            Update::Sensitivity(level) => self.set_dial(Dial::Sensitivity, i32::from(level)),
            // Refused, a sound may be tried again at once, as on the web.
            Update::BoardError(g) if g == self.generation => self.board_next = None,
            Update::Activity(g, a) if g == self.generation && !self.direct => self.activity = a,
            Update::Sources(g, sources) if g == self.generation => {
                let before = std::mem::replace(&mut self.sources, sources);
                self.sources_changed(&before);
            }
            Update::Streams(g, streams) if g == self.generation => {
                self.streams = streams;
                self.drop_sealed();
            }
            Update::Preview(g, epoch, p)
                if g == self.generation
                    && epoch == self.video_epoch
                    && self.sees_camera()
                    && self.capture.is_some() =>
            {
                self.preview = Some(p)
            }
            Update::SharePreview(g, epoch, p)
                if g == self.generation
                    && epoch == self.share_epoch
                    && self.sharing()
                    && !self.share_hidden
                    && self.routes.monitor
                    && (!self.stage.hidden || self.pinned_own()) =>
            {
                self.share_picture = Some(p)
            }
            Update::Picture(g, t, p) if g == self.generation => self.picture(t, p),
            Update::Speakers(g, ids) if g == self.generation => self.stage.speakers = ids,
            Update::Link(g, rtt, loss) if g == self.generation => self.link.observe(rtt, loss),
            Update::Unsteady(g, broken) if g == self.generation => self.unsteady = broken,
            Update::CameraOpen(g, epoch) if g == self.generation && epoch == self.video_epoch => {
                self.camera_opens = false
            }
            Update::CameraChanged(g, epoch, became)
                if g == self.generation && epoch == self.video_epoch =>
            {
                match became {
                    Ok(()) => self.solved(problem::Kind::Camera),
                    Err(why) => self.problem = Some(problem::Problem::video(Source::Camera, why)),
                }
            }
            Update::VideoError(g, epoch, kind, why)
                if g == self.generation
                    && epoch
                        == if kind == Source::Camera {
                            self.video_epoch
                        } else {
                            self.share_epoch
                        } =>
            {
                self.stop(kind);
                self.problem = Some(problem::Problem::video(kind, why));
            }
            Update::VideoEnded(g, epoch, kind)
                if g == self.generation
                    && epoch
                        == if kind == Source::Camera {
                            self.video_epoch
                        } else {
                            self.share_epoch
                        } =>
            {
                self.stop(kind)
            }
            Update::Roster(r)
                if self.rooms.iter().any(|c| c.id == r.channel_id)
                    && self
                        .sequences
                        .get(&r.channel_id)
                        .is_none_or(|s| *s < r.sequence) =>
            {
                self.sequences.insert(r.channel_id.clone(), r.sequence);
                let active = self
                    .current
                    .is_some_and(|i| self.rooms[i].id == r.channel_id);
                self.members.insert(r.channel_id, r.participants);
                if active {
                    self.send_stage()
                }
            }
            Update::Opening(g, waits) if g == self.generation => self.opening = waits,
            Update::Connected(g) if g == self.generation => {
                self.connected = true;
                self.media_lost = false;
                if self
                    .problem
                    .as_ref()
                    .is_some_and(|p| p.message == problem::MEDIA_LOST)
                {
                    self.settled()
                }
            }
            Update::Moved(g, room) if g == self.generation && !self.direct => self.moved(room),
            // The server may have started anew and count its lists from the
            // start. With the seat back, what was wrong before is over.
            Update::Reconnecting(g, away) if g == self.generation => {
                self.reconnecting = away;
                self.media_lost &= away;
                self.sequences.clear();
                if !away
                    && self.problem.as_ref().is_some_and(|p| {
                        [
                            problem::MEDIA_LOST,
                            problem::REJOIN_FAILED,
                            problem::SIGNAL_FAILED,
                        ]
                        .contains(&p.message)
                    })
                {
                    self.settled()
                }
            }
            Update::RejoinFailed(g) if g == self.generation => {
                self.problem = Some(problem::Problem::rejoin_failed(self.seat()))
            }
            Update::SignalFailed(g) if g == self.generation => {
                self.problem = Some(problem::Problem::signal_failed(self.seat()))
            }
            // As the web's: the seat stays, and joining again from the
            // notice starts over.
            Update::MediaLost(g) if g == self.generation => {
                self.media_lost = true;
                self.problem = Some(problem::Problem::media_lost(self.seat()))
            }
            // Said again each round while it lasts, so it shows once the
            // notice has room: another trouble goes first, as on the web.
            Update::Unheard(g, unheard) if g == self.generation => {
                use problem::{Kind, Problem};
                self.unheard = unheard;
                if !unheard {
                    self.solved(Kind::Unheard)
                } else if (self.problem.as_ref()).is_none_or(|p| p.kind == Kind::Transport) {
                    self.problem = Some(Problem::unheard(self.seat()))
                }
            }
            Update::Encrypted(g) if g == self.generation && self.direct => self.encrypted = true,
            Update::Device(g, kind, change) if g == self.generation => self.fell_back(kind, change),
            Update::Failed(g, msg) if g == self.generation => {
                let problem = problem::Problem::ended(msg, self.seat());
                self.reset(None);
                // The web leaves the room, with its sound, only when the
                // server ended the seat; a failed link keeps its place.
                if problem.server_ended() {
                    self.farewell()
                }
                self.problem = Some(problem);
                return Some(msg);
            }
            _ => {}
        }
        None
    }
}
// Announced when this device's keys go: an encrypted call ends.
type Ends = watch::Receiver<()>;
type KeyRequests = tokio::sync::mpsc::Sender<crate::e2ee::CallKeys>;
// The epoch an encrypted direct call starts with, decided by the chat task
// as for the next message.
async fn call_keys(requests: &KeyRequests, target: &Target) -> ResultWire<Arc<crate::e2ee::Epoch>> {
    let (reply, answer) = tokio::sync::oneshot::channel();
    let (id, peer) = (target.id.clone(), target.peer_id.clone());
    let ask = crate::e2ee::CallKeys::Start(id, peer, reply);
    requests.send(ask).await.map_err(|_| LOST)?;
    answer.await.map_err(|_| LOST)?
}
// Whether a plain direct call may start: the chat task checks the consent
// this device keeps and the conversation on the server.
async fn plain(requests: &KeyRequests, target: &Target) -> ResultWire<()> {
    let (reply, answer) = tokio::sync::oneshot::channel();
    let (id, peer) = (target.id.clone(), target.peer_id.clone());
    let ask = crate::e2ee::CallKeys::Plain(id, peer, reply);
    requests.send(ask).await.map_err(|_| LOST)?;
    answer.await.map_err(|_| LOST)?
}
async fn run_calls(
    api: Arc<Api>,
    mut rx: Receiver,
    out: &outbox::Outbox,
    mut keys: Ends,
    requests: KeyRequests,
) {
    loop {
        let next = rx.borrow_and_update().clone();
        let Some(target) = next else {
            if rx.changed().await.is_err() {
                break;
            }
            continue;
        };
        let generation = target.generation;
        // A lock from here on ends the call, even before its keys arrive.
        keys.mark_unchanged();
        let ends = keys.clone();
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
                #[cfg(target_os = "macos")]
                let _exact = timers::Exact::keep();
                tokio::select!{
                    biased;
                    _=keys.changed(), if target.encrypted=>Err(LOST),
                    value=join(&api,&target,&mut settings,out,&requests,ends)=>value,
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
    // The epochs this call was given: their echo asks for nothing.
    epochs: Vec<String>,
    // The conversation's keys changed: the call asks for the epoch the next
    // message would take.
    rekey: bool,
    // A plain call's conversation was switched on, or the other side
    // encrypts: the call asks for an epoch to follow them with.
    follow: bool,
    ws: Hub,
    /// How the call stands with the hub, and what just became of that.
    line: reseat::Line,
    turn: Option<reseat::Turn>,
    direct: bool,
    encrypted: bool,
    server: String,
    directory: Directory,
    channel: String,
    session: String,
    /// The media server takes the camera and the screen in two layers.
    simulcast: bool,
    /// The media session's own calls not answered yet, each with the
    /// session it was for, or none for an opening.
    media: std::collections::VecDeque<(u64, Option<String>)>,
    /// The opening of the next session, while it waits for the hub.
    opening: Option<u64>,
    /// Calls made for an activity's cameras, and the answers to them: none
    /// of them is the call's own.
    asides: Vec<u64>,
    answers: Vec<Value>,
    /// The session is gone: the server closed it or refused one of its calls.
    gone: bool,
    /// The hub just opened the next session.
    opened: bool,
    /// The hub refused to pass on how this side stands.
    unsaid: bool,
    /// A moderator moved the seat before the call was up.
    moved: bool,
    id: u64,
    /// The first call made for the room the seat is in: what comes back of
    /// an earlier one concerns the room it was moved from.
    since: u64,
    /// Members whose own join sound the server announced; the call's
    /// generic join sound skips them, as the web does.
    announced: Vec<String>,
}
impl Link {
    /// Calls a method of the hub. Without a seat nobody would hear it, and
    /// all of it is said anew once the call has one again.
    async fn call(&mut self, method: &str, args: Value) -> ResultWire<()> {
        if self.away() {
            return Ok(());
        }
        self.id += 1;
        let message = json!({"type":"call","id":self.id,"method":method,"args":args});
        let sent = self.ws.send(Message::text(message.to_string()));
        match timeout(Duration::from_secs(3), sent).await {
            Ok(Ok(())) => Ok(()),
            _ => self.unsent(),
        }
    }
    /// Calls for an activity's cameras; its answer waits in `answers`.
    async fn aside(&mut self, method: &str, args: Value) -> ResultWire<u64> {
        self.call(method, args).await?;
        self.asides.push(self.id);
        Ok(self.id)
    }
    async fn read(&mut self) -> ResultWire<Value> {
        loop {
            match self.heard().await {
                Some(Message::Text(t)) => {
                    let v: Value = serde_json::from_str(&t).map_err(|_| INVALID)?;
                    if v["type"] == "event" {
                        let name = v["name"].as_str();
                        // This socket can receive revocation while chat is
                        // blocked on HTTP. Stop media before any revalidation.
                        if name == Some("SessionEnded")
                            || (self.direct
                                && self.encrypted
                                && name == Some("EncryptionAccountChanged"))
                        {
                            return Err(LOST);
                        }
                        if matches!(
                            name,
                            Some(
                                "ServerAccessRevoked"
                                    | "PermissionsChanged"
                                    | "ChannelAccessChanged"
                            )
                        ) && v["data"]
                            .get("serverId")
                            .is_none_or(|id| id == &self.server)
                        {
                            return Err(REVOKED);
                        }
                        // Only a server channel's seat is ever moved.
                        if name == Some("VoiceChannelMoved")
                            && !self.direct
                            && v["data"]["fromChannelId"] == self.channel
                            && let Some(to) = v["data"]["toChannelId"].as_str()
                            && !to.is_empty()
                            && to != self.channel
                        {
                            self.go_to(to.to_owned());
                            return Ok(Value::Null);
                        }
                        if v["data"]["channelId"] == self.channel {
                            self.directory.receive(&v)?;
                            // As on the web, the other side leaving ends
                            // nothing, however long they stay away, and
                            // neither does whether they encrypt: the media
                            // waits until they are here and both agree, and a
                            // plain call follows one that encrypts
                            // (webrtc.ts 851–853, 880–884).
                            if self.direct
                                && (name == Some("DirectCallDeclined") || self.directory.mismatch())
                            {
                                return Err(LOST);
                            }
                            if self.direct
                                && !self.encrypted
                                && name == Some("VoiceSignal")
                                && self.directory.peer_encrypts()
                            {
                                self.follow = true;
                            }
                        }
                        if self.direct && v["data"]["conversationId"] == self.channel {
                            let epoch = &v["data"]["epoch"]["id"];
                            match name {
                                // Switching encryption off leaves an
                                // encrypted call on the epoch it has, and
                                // switching it on makes a plain call follow,
                                // as the web's (callCrypto.ts 13–14,
                                // webrtc.ts 1077–1085).
                                Some("DirectEncryptionChanged") => {
                                    self.follow |=
                                        !self.encrypted && v["data"]["encryption"]["state"] == "on"
                                }
                                // As the web's call (callCrypto.ts 108–110,
                                // 219–244): changed keys, or an epoch it was
                                // not given, ask for the epoch the next
                                // message would take, and the call goes on
                                // meanwhile. A plain call has no keys.
                                Some("DirectEncryptionKeysChanged") => self.rekey |= self.encrypted,
                                Some("DirectEncryptionEpochCreated")
                                    if !self.epochs.iter().any(|id| epoch == id.as_str()) =>
                                {
                                    self.rekey |= self.encrypted
                                }
                                _ => {}
                            }
                        }
                    }
                    if !self.direct
                        && v["type"] == "event"
                        && v["name"] == "JoinSoundPlayed"
                        && v["data"]["channelId"] == self.channel
                        && let Some(user) = v["data"]["triggeredByUserId"].as_str()
                        && self.announced.len() < 64
                    {
                        self.announced.push(user.to_owned());
                    }
                    if !self.direct
                        && v["type"] == "event"
                        && v["data"]["channelId"] == self.channel
                        && matches!(
                            v["name"].as_str(),
                            Some("SoundboardPlayed" | "JoinSoundPlayed")
                        )
                    {
                        let arrival = v["name"] == "JoinSoundPlayed";
                        self.board.event(&self.api, &v["data"], arrival, self.deaf);
                    }
                    if matches!(v["type"].as_str(), Some("result" | "error"))
                        && let Some(id) = v["id"].as_u64()
                        && (id < self.since || self.confirmed(id, v["type"] == "result")?)
                    {
                        return Ok(Value::Null);
                    }
                    if matches!(v["type"].as_str(), Some("result" | "error"))
                        && let Some(i) = self.asides.iter().position(|id| v["id"] == *id)
                    {
                        self.asides.swap_remove(i);
                        self.answers.push(v);
                        return Ok(Value::Null);
                    }
                    // The media session's own calls: a refusal loses the
                    // session and never the call (webrtcSfu.ts 450, 806).
                    if matches!(v["type"].as_str(), Some("result" | "error"))
                        && let Some(i) = self.media.iter().position(|(id, _)| v["id"] == *id)
                    {
                        let (id, session) = self.media.remove(i).unwrap_or_default();
                        let opening = self.opening == Some(id);
                        let current = session.map_or(opening, |s| s == self.session);
                        if opening {
                            self.opening = None
                        }
                        if current && v["type"] == "error" {
                            self.gone = true
                        } else if opening {
                            match v["value"]["sessionId"].as_str() {
                                Some(next) => (self.session, self.opened) = (next.to_owned(), true),
                                None => self.gone = true,
                            }
                        }
                        return Ok(Value::Null);
                    }
                    if self.board.response(&v) {
                        return Ok(v);
                    }
                    // With a seat, only how this side stands is said without
                    // waiting for the answer, and its refusal ends nothing
                    // (webrtc.ts `send`).
                    if v["type"] == "error" {
                        if matches!(self.line, reseat::Line::Joining) {
                            return Err(CONNECT);
                        }
                        self.unsaid = true;
                        return Ok(Value::Null);
                    }
                    if v["type"] == "event" && v["data"]["channelId"] == self.channel {
                        match v["name"].as_str() {
                            Some("VoiceChannelKicked")
                                if v["data"]["reason"] == "access-revoked" =>
                            {
                                return Err(REVOKED);
                            }
                            Some("VoiceChannelKicked") => return Err(KICKED),
                            Some("VoiceSessionReplaced") => return Err(REPLACED),
                            // One replaced by a newer session of this call
                            // closes unheeded; this one's is lost, and the
                            // call opens another.
                            Some("MediaSessionClosed")
                                if !self.session.is_empty()
                                    && v["data"]["sessionId"]
                                        .as_str()
                                        .is_none_or(|id| id == self.session) =>
                            {
                                self.gone = true
                            }
                            _ => {}
                        }
                    }
                    return Ok(v);
                }
                Some(Message::Ping(_) | Message::Pong(_)) => continue,
                _ => return Err(self.broken()),
            }
        }
    }
    /// Waits for what the chat task decides before a private call starts,
    /// which takes until its own connection is back. When the other side
    /// called and hangs up meanwhile, there is nothing to answer any more,
    /// and a seat taken now would call them.
    async fn decided<T>(&mut self, answer: impl Future<Output = ResultWire<T>>) -> ResultWire<T> {
        let mut answer = std::pin::pin!(answer);
        let mut called = false;
        loop {
            tokio::select! {
                biased;
                frame = self.read() => {
                    frame?;
                    let here = self.directory.peer_here();
                    if called && !here {
                        return Err(LOST);
                    }
                    called = here;
                }
                answer = &mut answer => return answer,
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
        if kind == "state" {
            return self.call("SendVoiceSignal", json!([data])).await;
        }
        // With no session there is no one to tell: the next session's offer
        // and the list that follows it say everything again.
        if self.session.is_empty() {
            return Ok(());
        }
        data["sessionId"] = Value::String(self.session.clone());
        self.call("SendMediaSignal", json!([data])).await?;
        self.answered_by(Some(self.session.clone()));
        Ok(())
    }
    /// Asks the hub for the next media session; the answer comes to `read`.
    async fn open_session(&mut self) -> ResultWire<()> {
        if self.away() {
            return Ok(());
        }
        self.call("OpenMediaSession", json!([self.channel])).await?;
        self.opening = Some(self.id);
        self.answered_by(None);
        Ok(())
    }
    /// The last call is the media session's: its answer is waited for.
    fn answered_by(&mut self, session: Option<String>) {
        if self.media.len() == 64 {
            self.media.pop_front();
        }
        self.media.push_back((self.id, session));
    }
    /// The session is over: nothing of it is heard from any more.
    fn forget_session(&mut self) {
        self.session.clear();
        (self.opening, self.gone, self.opened) = (None, false, false);
    }
    async fn state(
        &mut self,
        muted: bool,
        published: [Option<u64>; 2],
        watching: Option<&Track>,
    ) -> ResultWire<()> {
        let [camera, screen] = published;
        let camera = camera.map(|run| Source::Camera.stream(run));
        let screen = screen.map(|run| Source::Screen.stream(run));
        let mut state = json!({"muted":muted,"cameraStreamId":camera,"screenStreamId":screen,"encrypted":self.encrypted});
        if let Some(track) = watching.filter(|t| t.source == Source::Screen) {
            state["watching"] = json!({"userId":track.user,"streamId":track.stream});
        }
        self.signal("state", state).await
    }
}
/// What a call holds before it takes its seat, and what the others were told
/// of its mute as it did.
struct Ready {
    devices: audio::Devices,
    crypto: Option<sframe::Session>,
    muted: bool,
}
/// What was chosen since for the seat `target` asked for.
fn newest(target: &Target, settings: &Receiver) -> Target {
    let now = settings.borrow().clone();
    now.filter(|now| now.generation == target.generation)
        .unwrap_or_else(|| target.clone())
}
/// Opens the microphone of a call that is about to begin, before anybody
/// sees it, as the web does (webrtc.ts `openMicrophone`). A call muted
/// meanwhile begins without it, and so does one whose microphone does not
/// open, or not soon: the person is told, hears the others, and is heard once
/// it does.
async fn microphone(
    target: &Target,
    settings: &Receiver,
    out: &outbox::Outbox,
) -> ResultWire<audio::Devices> {
    let mut devices = audio::Devices::default();
    loop {
        let now = newest(target, settings);
        devices.route(&now.routes);
        peer::keep_devices(&mut devices, &now, false, false, out).await;
        if now.muted || devices.microphone().is_some() || devices.speechless() {
            return Ok(devices);
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}
async fn join(
    api: &Api,
    target: &Target,
    settings: &mut Receiver,
    out: &outbox::Outbox,
    requests: &KeyRequests,
    ends: Ends,
) -> ResultWire<()> {
    let (mut link, ready) = timeout(Duration::from_secs(20), async {
        let mut link = Link {
            api: api.clone(),
            board: Default::default(),
            deaf: target.deaf,
            epochs: Vec::new(),
            rekey: false,
            follow: false,
            ws: socket::open(api).await?,
            line: Default::default(),
            turn: None,
            direct: target.direct,
            encrypted: target.encrypted,
            server: api.server.clone(),
            directory: Directory::new(target.peer_id.clone(), target.encrypted),
            channel: target.id.clone(),
            session: String::new(),
            simulcast: false,
            media: Default::default(),
            opening: None,
            asides: Vec::new(),
            answers: Vec::new(),
            gone: false,
            opened: false,
            unsaid: false,
            moved: false,
            id: 0,
            since: 0,
            announced: Vec::new(),
        };
        if link.read().await?["type"] != "ready" {
            return Err(INVALID);
        }
        let crypto = match (target.direct, target.encrypted) {
            (true, true) => {
                let epoch = link.decided(call_keys(requests, target)).await?;
                link.epochs.push(epoch.id().to_owned());
                Some(epoch.call(api, &target.id, &target.peer_id).await?)
            }
            (true, false) => {
                link.decided(plain(requests, target)).await?;
                None
            }
            (false, false) => None,
            _ => return Err(CONNECT),
        };
        if let Some(session) = &crypto {
            link.directory.local_id = Some(session.local_id.clone());
        }
        let opening = |waits| out.emit(Event::Voice(Update::Opening(target.generation, waits)));
        opening(true).await;
        let devices = link.decided(microphone(target, settings, out)).await?;
        opening(false).await;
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
        // A moderator may move the seat before the call is up: it is taken in
        // the other room then, and the session opens there.
        let mut followed = false;
        let opened = loop {
            match link.invoke("JoinVoice").await {
                Err(CONNECT) if followed => return Err(UNFOLLOWED),
                seat => seat?,
            };
            // A sound asked for before the seat was given is refused, as the
            // hub refuses it to the web.
            let now = newest(target, settings);
            if link.board.apply(&now.board, now.deaf).is_some() {
                let refused = Update::BoardError(target.generation);
                out.emit(Event::Voice(refused)).await;
            }
            if !link.moved {
                let opened = link.invoke("OpenMediaSession").await;
                if !link.moved {
                    break opened?;
                }
            }
            (link.moved, followed) = (false, true);
            let room = link.channel.clone();
            out.emit(Event::Voice(Update::Moved(target.generation, room)))
                .await;
        };
        link.session = opened["sessionId"].as_str().ok_or(INVALID)?.to_string();
        link.simulcast = opened["cameraSimulcast"] == true;
        link.directory.joined = false;
        let ready = Ready {
            muted: newest(target, settings).muted || devices.speechless(),
            devices,
            crypto,
        };
        link.state(ready.muted, [None; 2], None).await?;
        link.seated();
        Ok((link, ready))
    })
    .await
    .map_err(|_| CONNECT)??;
    peer::run(&mut link, target, settings, out, ready, requests, ends).await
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
            ..Default::default()
        })
        .collect();
    fresh_controller(channels, HashMap::from([("Przy ognisku".into(), members)])).0
}
/// A detached controller that keeps its settings in `file` and starts from
/// what is kept there, for tests of what is saved. It writes what changed
/// when asked to and when it goes; the returned guard keeps it connected.
#[cfg(feature = "fixtures")]
pub fn fixture_kept(file: std::path::PathBuf) -> (Controller, Box<dyn std::any::Any>) {
    let (mut ui, rx) = fresh_controller(vec![], HashMap::new());
    ui.kept_by(Arc::new(preferences::Keeper::open(Some(file))));
    (ui, Box::new(rx))
}
