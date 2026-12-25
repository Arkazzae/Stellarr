//! A room runs only while its dialog owns the command sender. Access tokens
//! and frame IDs never enter the view, logs, or persistent storage.
use super::*;
use crate::Event;
use std::sync::Arc;
use std::sync::atomic::{AtomicU16, Ordering::Relaxed};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

use files::Files;

pub mod dock;
mod files;
pub(crate) mod listing;
mod page;
#[cfg(test)]
mod probe;
mod quiz;
mod running;
mod stream;
pub mod window;
pub use files::{CERTIFICATE, Cookie};
#[cfg(any(test, feature = "fixtures"))]
pub use page::Calls;
pub use page::{
    Caller, Device, DeviceAsk, DeviceWord, DockAsk, DockState, Local, Page, Reply, Tile,
    device_push, level_push, local, shell_push, stop_push, volume_push, volume_pushed,
};
pub use quiz::{Board, Move};
pub use running::Running;
pub(crate) use running::{running, told};

const UNSUPPORTED: &str = "Ta wersja aktywności nie obsługuje natywnego quizu.";
const ENDED: &str = "Sesja wygasła lub utracono dostęp do aktywności.";
const CHANGED: &str = "Katalog się zmienił. Odśwież i wybierz aktywność ponownie.";
const RUNNING: &str = "Na kanale trwa inna aktywność.";
pub const FULL: &str = "Wszystkie miejsca są zajęte.";
const NOT_HOST: &str = "Tylko prowadzący może zakończyć grę.";
const NOT_HOST_SWAP: &str = "Zmienić aktywność może tylko osoba, która prowadzi.";
pub const LEFT: &str = "Opuszczono aktywność.";
pub const FINISHED: &str = "Zakończono aktywność.";
pub const TAKEN: &str = "Twoje miejsce przejęło inne urządzenie.";
pub const STOPPED: &str = "Aktywność została zakończona.";
pub const LOST: &str = "Połączenie zerwane. Miejsce w aktywności wygasło.";
const UNCONFIRMED: &str = "Nie potwierdzono wyjścia. Sesja wygaśnie.";
/// A lost connection keeps the seat this long, under the server's 60 s lease.
/// Tests wait a few seconds instead.
const GRACE: Duration = Duration::from_secs(if cfg!(test) { 4 } else { 45 });
/// How often the channel list renews the lease, as the web client does. The
/// server drops a seat after 60 s without one.
const RENEW: Duration = Duration::from_secs(if cfg!(test) { 2 } else { 10 });
/// How often the room task passes when nothing else wakes it.
const TICK: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    List(String),
    Launch(String, Box<Entry>),
    /// Swap the activity running on a voice channel for this one, which only
    /// its host may do. The one that ran ends for everybody in it.
    Replace(String, Box<Entry>),
}
impl Request {
    /// Refused, answered as it would be: with the place it was for and the
    /// activity it was to start, so that the refusal reaches what asked,
    /// whatever else waits for an answer.
    pub(super) fn refused(&self, reason: &'static str) -> View {
        match self {
            Self::List(p) => View::Unlisted(p.clone(), 0, reason),
            Self::Launch(p, e) | Self::Replace(p, e) => {
                View::Refused(p.clone(), e.install.clone(), reason)
            }
        }
    }
}
#[derive(Debug, Deserialize, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub install: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub running: bool,
    pub supported: bool,
    pub devices: Option<Vec<String>>,
    pub seats: Option<usize>,
    pub min_players: Option<usize>,
    pub categories: Option<Vec<String>>,
    pub author: Option<Author>,
    pub permissions: Vec<String>,
    pub solo: bool,
    /// The package's own pictures, served by this server.
    #[serde(default)]
    pub artwork: Artwork,
}
/// Paths of an activity's icon and cover, when its manifest declares them.
#[derive(Debug, Deserialize, Clone, Default, PartialEq, Eq)]
pub struct Artwork {
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub cover: Option<String>,
}
/// Why a package can or cannot run here, decided before any launch request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Support {
    Ready,
    /// The manifest leaves out desktop devices.
    Device,
    /// No `[native:<kind>]` declaration: the package is HTML and JavaScript,
    /// which runs as a page where the app can show one.
    Page,
    /// A declared kind this version does not know.
    Unknown,
    /// A known kind whose package breaks its rules.
    Invalid,
}
impl Support {
    pub fn reason(self) -> &'static str {
        match self {
            Self::Ready => "",
            Self::Device => "Ta aktywność nie działa na komputerze.",
            Self::Page => "Ta aktywność działa tylko w kliencie WWW.",
            Self::Unknown => "Ta wersja aplikacji nie zna tego rodzaju aktywności.",
            Self::Invalid => UNSUPPORTED,
        }
    }
}
impl Entry {
    /// The declared kind, from a description starting `[native:<kind>] `.
    pub fn kind(&self) -> Option<&str> {
        let rest = self.description.strip_prefix("[native:")?;
        let (kind, _) = rest.split_once("] ")?;
        (!kind.is_empty()
            && kind.len() <= 32
            && kind
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-'))
        .then_some(kind)
    }
    pub fn support(&self) -> Support {
        if !self.supported {
            return Support::Device;
        }
        if !self.description.starts_with("[native:") {
            return if uuid::Uuid::parse_str(&self.install).is_ok() {
                Support::Page
            } else {
                Support::Invalid
            };
        }
        let Some(kind) = self.kind() else {
            return Support::Invalid;
        };
        let Some(fits) = Kind::rules(kind) else {
            return Support::Unknown;
        };
        // A native kind runs no page, so it asks for no device or host.
        if !self.permissions.is_empty()
            || uuid::Uuid::parse_str(&self.install).is_err()
            || !fits(self)
        {
            return Support::Invalid;
        }
        Support::Ready
    }
    /// A declared native kind that runs.
    pub fn native(&self) -> bool {
        self.support() == Support::Ready
    }
    /// An HTML package, which runs as a page.
    pub fn page(&self) -> bool {
        self.support() == Support::Page
    }
    /// What the room task runs: a native kind or a page.
    fn runs(&self) -> bool {
        self.native() || self.page()
    }
    /// The description people read, without the declaration.
    pub fn summary(&self) -> &str {
        match self.kind() {
            Some(kind) => self.description[kind.len() + 10..].trim_start(),
            None => &self.description,
        }
    }
    /// The same release, whichever place listed it: `running` is per place.
    fn same(&self, other: &Self) -> bool {
        Self {
            running: other.running,
            solo: other.solo,
            artwork: other.artwork.clone(),
            ..self.clone()
        } == *other
    }
}
#[derive(Debug, Deserialize, Clone, PartialEq, Eq)]
pub struct Author {
    pub name: String,
}
#[derive(Debug, Deserialize, Clone, PartialEq, Eq)]
pub struct Owner {
    #[serde(default)]
    pub id: String,
    pub name: String,
}
#[derive(Debug, Deserialize, Clone, PartialEq, Eq)]
pub struct Live {
    pub install: String,
    pub participants: Vec<String>,
    pub host: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub seats: Option<usize>,
    #[serde(default)]
    pub icon: Option<String>,
}
impl Live {
    /// No seat left for `me`; somebody already inside keeps theirs.
    pub fn full(&self, me: &str) -> bool {
        self.seats.is_some_and(|s| self.participants.len() >= s)
            && !self.participants.iter().any(|p| p == me)
    }
}
#[derive(Debug, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Library {
    pub activities: Vec<Entry>,
    pub live: Option<Live>,
    pub voice_only: Vec<String>,
    pub owner: Option<Owner>,
    #[serde(default)]
    pub viewer_is_owner: bool,
}
impl Library {
    /// The covers and icons the picker and the bar draw.
    pub fn art(&self) -> impl Iterator<Item = &str> {
        self.activities
            .iter()
            .flat_map(|e| [e.artwork.cover.as_deref(), e.artwork.icon.as_deref()])
            .chain(self.live.iter().map(|l| l.icon.as_deref()))
            .flatten()
    }
}
/// Who is inside and who hosts, the same for every kind of activity.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Presence {
    /// Names of the people connected now.
    pub players: Vec<String>,
    /// Everybody the room knows, connected or not, as (user ID, name).
    pub roster: Vec<(String, String)>,
    pub host: bool,
    /// Who hosts when it is somebody else; empty when unknown.
    pub host_name: String,
    /// Who takes over when the host leaves; empty when nobody would.
    pub successor: String,
    /// Whether anybody would stay after you leave.
    pub others: bool,
    /// People inside, from the channel list where there is one.
    pub inside: usize,
    pub seats: Option<usize>,
    /// The connection dropped and the room task is retrying.
    pub offline: bool,
    pub warning: Option<&'static str>,
}
impl Presence {
    /// The people a room read names.
    pub(super) fn from_room(v: &Value) -> ResultWire<Self> {
        let people = v["participants"].as_array().ok_or(INVALID)?;
        Ok(Self {
            players: people
                .iter()
                .filter(|p| p["connected"] == true)
                .filter_map(|p| p["name"].as_str().map(str::to_owned))
                .collect(),
            roster: people
                .iter()
                .filter_map(|p| {
                    Some((p["id"].as_str()?.to_owned(), p["name"].as_str()?.to_owned()))
                })
                .take(256)
                .collect(),
            ..Self::default()
        })
    }
    /// The host rule from the channel list: whoever hosts, and whoever has
    /// been inside longest after them takes over when they leave.
    pub fn summarize(&mut self, live: Option<&Live>, me: &str, personal: bool) {
        let name = |id: &str| {
            self.roster
                .iter()
                .find(|(i, _)| i == id)
                .map(|(_, n)| n.clone())
                .unwrap_or_default()
        };
        match live {
            Some(l) if !personal => {
                let next = l.participants.iter().find(|id| *id != me);
                self.host = l.host == me;
                self.host_name = if self.host {
                    String::new()
                } else {
                    name(&l.host)
                };
                self.successor = next.map(|id| name(id)).unwrap_or_default();
                self.others = next.is_some();
                self.inside = l.participants.len();
                self.seats = l.seats;
            }
            _ => {
                self.host |= personal;
                self.host_name.clear();
                self.successor.clear();
                self.others = !personal && self.roster.iter().any(|(id, _)| id != me);
                self.inside = self.players.len().max(1);
            }
        }
    }
}
/// What one kind of activity shows, under the same presence, phase and bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Content {
    Quiz(Board),
    /// A package page, which the app shows in its engine.
    Page(Page),
    /// The room task's stand-in kind in tests: a counter.
    #[cfg(test)]
    Probe(u64),
}
/// Whether the content can be used.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Ready,
    /// Loading again after a reload; the seat stays.
    Loading,
    /// The content could not load. The seat stays until a reload or a leave.
    Failed(&'static str),
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct State {
    pub presence: Presence,
    pub content: Content,
    pub phase: Phase,
}
impl State {
    pub fn quiz(&self) -> Option<&Board> {
        match &self.content {
            Content::Quiz(b) => Some(b),
            _ => None,
        }
    }
    pub fn page(&self) -> Option<&Page> {
        match &self.content {
            Content::Page(p) => Some(p),
            _ => None,
        }
    }
}
#[derive(Debug)]
pub enum View {
    Catalogue(String, Library),
    Playing(String, Handle, Box<State>),
    Update(String, Box<State>),
    Closed(String, &'static str),
    /// A launch of this install for this place failed.
    Refused(String, String, &'static str),
    /// The list for this place failed: the server's answer, 0 where none
    /// came, and why.
    Unlisted(String, u16, &'static str),
}
#[derive(Debug)]
pub enum Input {
    /// A move in the quiz; other kinds take their own.
    Quiz(Move),
    #[cfg(test)]
    Probe(u64),
    /// Load the content again from the start, keeping the seat.
    Reload,
    Leave,
    End,
    /// Ask the server now who hosts, after a hub hint.
    Check,
}
#[derive(Debug)]
pub struct Handle {
    pub id: String,
    pub install: String,
    pub title: String,
    sender: mpsc::Sender<Input>,
    caller: Option<Caller>,
    seat: Option<Lease>,
}
/// The seat in an activity of the call, by which the server gives the
/// cameras of that activity to the call's connection and to nobody else.
#[derive(Clone, PartialEq, Eq)]
pub struct Lease {
    install: String,
    access: String,
}
impl Lease {
    pub(crate) fn parts(&self) -> (&str, &str) {
        (&self.install, &self.access)
    }
    #[cfg(any(test, feature = "fixtures"))]
    pub fn fixture(install: &str) -> Self {
        Self {
            install: install.into(),
            access: "fixture".into(),
        }
    }
}
// The access is a secret, so it stays out of anything that is logged.
impl std::fmt::Debug for Lease {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Lease").finish_non_exhaustive()
    }
}
impl Handle {
    /// Its seat, for a page in a call; none for your own activity, which
    /// has no one else in it.
    pub fn lease(&self) -> Option<Lease> {
        self.seat.clone()
    }
    pub fn submit(&self, input: Input) -> bool {
        self.sender.try_send(input).is_ok()
    }
    /// The page's caller; None for native kinds.
    pub fn caller(&self) -> Option<Caller> {
        self.caller.clone()
    }
    #[cfg(any(test, feature = "fixtures"))]
    pub fn fixture(id: &str, install: &str, title: &str) -> (Self, mpsc::Receiver<Input>) {
        let (sender, receiver) = mpsc::channel(4);
        let handle = Self {
            id: id.into(),
            install: install.into(),
            title: title.into(),
            sender,
            caller: None,
            seat: None,
        };
        (handle, receiver)
    }
    /// A page's handle whose calls the test answers itself.
    #[cfg(any(test, feature = "fixtures"))]
    pub fn page_fixture(
        id: &str,
        install: &str,
        title: &str,
    ) -> (Self, mpsc::Receiver<Input>, Calls) {
        let (mut handle, receiver) = Self::fixture(id, install, title);
        let (caller, calls) = Calls::new();
        handle.caller = Some(caller);
        (handle, receiver, calls)
    }
    /// The same with a seat, as in an activity of the call.
    #[cfg(any(test, feature = "fixtures"))]
    pub fn seated(mut self) -> Self {
        self.seat = Some(Lease::fixture(&self.install));
        self
    }
}
struct Host {
    api: Api,
    base: String,
    me: String,
    /// The status of the server's last answer, 0 before the first.
    answered: Arc<AtomicU16>,
}
impl Host {
    async fn post(&self, path: &str, data: Value) -> ResultWire<Value> {
        let request = self
            .api
            .session(self.api.client.post(format!("{}/{path}", self.base)))
            .json(&data);
        self.answered.store(0, Relaxed);
        let response = request.send().await.map_err(|_| NETWORK)?;
        self.answered.store(response.status().as_u16(), Relaxed);
        match response.status().as_u16() {
            403 | 404 | 409 | 410 | 422 => {
                let problem: Value = crate::http::decode(response).await.unwrap_or_default();
                Err(match problem["code"].as_str() {
                    Some("full") => FULL,
                    Some("activity-running") => RUNNING,
                    Some("unsupported-device") => UNSUPPORTED,
                    Some("not-host") => NOT_HOST,
                    _ => ENDED,
                })
            }
            code => {
                crate::http::status(code)?;
                crate::http::decode(response).await
            }
        }
    }
    async fn list(&self, lease: Option<&Value>) -> ResultWire<Library> {
        serde_json::from_value(
            self.post("list", json!({"device":"desktop","lease":lease}))
                .await?,
        )
        .map_err(|_| INVALID)
    }
}
pub(crate) async fn catalogue(
    api: &Api,
    scope: &stellarr_cache::Scope,
    place: &str,
) -> ResultWire<Library> {
    if (!api.origin.starts_with("https://") && !cfg!(test)) || uuid::Uuid::parse_str(place).is_err()
    {
        return Err(INVALID);
    }
    Host {
        api: api.clone(),
        base: format!("{}/api/activities/{place}", api.origin),
        me: scope.user_id.clone(),
        answered: Arc::default(),
    }
    .list(None)
    .await
}
/// Lists and launches answer with the place they were for, so a refusal
/// reaches the card that asked even after the channel changed.
pub(super) async fn execute(
    api: &Api,
    scope: &stellarr_cache::Scope,
    request: Request,
    updates: mpsc::Sender<Event>,
) -> ResultWire<View> {
    let answered = Arc::default();
    match launch(api, scope, request.clone(), updates, &answered).await {
        Err(error) if error != crate::SESSION => Ok(match request.refused(error) {
            View::Unlisted(place, _, reason) => {
                View::Unlisted(place, answered.load(Relaxed), reason)
            }
            refused => refused,
        }),
        done => done,
    }
}
async fn launch(
    api: &Api,
    scope: &stellarr_cache::Scope,
    request: Request,
    updates: mpsc::Sender<Event>,
    answered: &Arc<AtomicU16>,
) -> ResultWire<View> {
    if !api.origin.starts_with("https://") && !cfg!(any(test, feature = "fixtures")) {
        return Err("Katalog aktywności wymaga HTTPS.");
    }
    let (place, wanted, replace) = match request {
        Request::List(p) => (p, None, false),
        Request::Launch(p, e) => (p, Some(e), false),
        Request::Replace(p, e) => (p, Some(e), true),
    };
    // Only a voice channel runs one activity that can be swapped.
    if (place != "personal" && uuid::Uuid::parse_str(&place).is_err())
        || (replace && place == "personal")
    {
        return Err(INVALID);
    }
    // A package that cannot run here is refused before any request.
    if let Some(entry) = &wanted
        && !entry.runs()
    {
        return Err(entry.support().reason());
    }
    let host = Host {
        api: api.clone(),
        base: format!("{}/api/activities/{place}", api.origin),
        me: scope.user_id.clone(),
        answered: answered.clone(),
    };
    let catalogue = host.list(None).await?;
    let Some(entry) = wanted else {
        return Ok(View::Catalogue(place, catalogue));
    };
    let Some(entry) = catalogue.activities.iter().find(|e| e.same(&entry)) else {
        return Err(CHANGED);
    };
    if !entry.runs() {
        return Err(entry.support().reason());
    }
    if let Some(live) = &catalogue.live {
        if live.install == entry.install {
            if live.full(&host.me) {
                return Err(FULL);
            }
        } else if !replace {
            return Err(RUNNING);
        } else if live.host != host.me {
            return Err(NOT_HOST_SWAP);
        }
    }
    let mut body = json!({"install":entry.install,"device":"desktop"});
    if replace {
        body["replace"] = json!(true);
    }
    let launch = host.post("launch", body).await.map_err(|e| match e {
        NOT_HOST if replace => NOT_HOST_SWAP,
        e => e,
    })?;
    let lease = json!({"install":launch["install"],"access":launch["access"]});
    let mut room = Room {
        push: false,
        place: place.clone(),
        host,
        lease,
        launch: Value::Null,
        files: None,
        frame: crate::new_message_id(),
        personal: place == "personal",
        live: None,
    };
    let (kind, state) = match room.open(entry, launch).await {
        Ok(pair) => pair,
        Err(error) => {
            let _ = room.leave().await;
            return Err(error);
        }
    };
    let (sender, receiver) = mpsc::channel(1);
    let id = crate::new_message_id();
    let text = |key: &str| room.lease[key].as_str().map(str::to_owned);
    let seat = (|| {
        Some(Lease {
            install: text("install")?,
            access: text("access")?,
        })
    })();
    let handle = Handle {
        id: id.clone(),
        install: entry.install.clone(),
        title: entry.name.clone(),
        sender,
        caller: kind.caller(),
        seat: seat.filter(|_| !room.personal),
    };
    tokio::spawn(room.run(
        id,
        scope.channel_id.clone(),
        kind,
        state.presence.clone(),
        receiver,
        updates,
    ));
    Ok(View::Playing(place, handle, Box::new(state)))
}

struct Room {
    push: bool,
    place: String,
    host: Host,
    lease: Value,
    /// The launch answer.
    launch: Value,
    /// Where it said the package's files are.
    files: Option<Files>,
    frame: String,
    personal: bool,
    /// What the channel list last said runs there.
    live: Option<Live>,
}

/// One kind of content the room runs. The room task keeps the lease, the
/// host check and who is inside for every kind; a kind loads what it needs,
/// gives the room its first state, and turns reads into what it shows and
/// moves into writes. It never sees the lease and never leaves or ends.
enum Kind {
    Quiz(quiz::Run),
    /// A package page reads and writes its room itself; the room task
    /// answers its calls.
    Page(page::Run),
    #[cfg(test)]
    Probe(probe::Probe),
}
impl Kind {
    /// The rule a declared kind adds to the generic ones; None for a kind
    /// this version does not know. See desktop/docs/activities.md.
    fn rules(kind: &str) -> Option<fn(&Entry) -> bool> {
        match kind {
            "quiz-v1" => Some(quiz::fits),
            #[cfg(test)]
            "probe-v1" => Some(probe::fits),
            _ => None,
        }
    }
    async fn load(room: &Room, kind: &str) -> ResultWire<Self> {
        match kind {
            "quiz-v1" => Ok(Self::Quiz(quiz::Run::load(room).await?)),
            #[cfg(test)]
            "probe-v1" => Ok(Self::Probe(probe::Probe::default())),
            _ => Err(UNSUPPORTED),
        }
    }
    /// Whether the room task reads the room for this kind.
    fn reads(&self) -> bool {
        !matches!(self, Self::Page(_))
    }
    fn caller(&self) -> Option<Caller> {
        match self {
            Self::Page(p) => Some(p.caller()),
            _ => None,
        }
    }
    /// A page's next call or what one found out; never for other kinds.
    async fn news(&mut self) -> page::News {
        match self {
            Self::Page(p) => p.news().await,
            _ => std::future::pending().await,
        }
    }
    /// The state a room starts from when nobody opened it yet.
    fn initial(&self) -> Value {
        match self {
            Self::Quiz(_) => quiz::Run::initial(),
            Self::Page(_) => Value::Null,
            #[cfg(test)]
            Self::Probe(_) => probe::Probe::initial(),
        }
    }
    /// The room opened: what the kind shows first.
    async fn opened(&mut self, room: &Room, opened: &Value) -> ResultWire<()> {
        match self {
            Self::Quiz(q) => q.opened(room, opened).await,
            Self::Page(_) => Ok(()),
            #[cfg(test)]
            Self::Probe(p) => p.read(opened).map(|_| ()),
        }
    }
    fn content(&self) -> Content {
        match self {
            Self::Quiz(q) => Content::Quiz(q.board.clone()),
            Self::Page(p) => Content::Page(p.page.clone()),
            #[cfg(test)]
            Self::Probe(p) => Content::Probe(p.count),
        }
    }
    /// A move made in the content; a warning when it no longer applies.
    /// Input for another kind is ignored.
    fn play(&mut self, input: Input) -> Option<&'static str> {
        match (self, input) {
            (Self::Quiz(q), Input::Quiz(m)) => q.play(m),
            #[cfg(test)]
            (Self::Probe(p), Input::Probe(n)) => p.play(n),
            _ => None,
        }
    }
    /// Sends what the kind still owes the room; a warning when it lost.
    async fn flush(&mut self, room: &Room) -> ResultWire<Option<&'static str>> {
        match self {
            Self::Quiz(q) => q.flush(room).await,
            Self::Page(_) => Ok(None),
            #[cfg(test)]
            Self::Probe(p) => p.flush(room).await,
        }
    }
    /// A read of the room: whether what it shows changed, and a warning.
    async fn read(
        &mut self,
        room: &Room,
        read: &Value,
    ) -> ResultWire<(bool, Option<&'static str>)> {
        match self {
            Self::Quiz(q) => q.read(room, read).await,
            Self::Page(_) => Ok((false, None)),
            #[cfg(test)]
            Self::Probe(p) => p.read(read).map(|changed| (changed, None)),
        }
    }
    /// Loads the kind again from the start; the room and its state stay.
    async fn reload(&mut self, room: &Room) -> ResultWire<()> {
        match self {
            Self::Quiz(q) => q.reload(room).await,
            Self::Page(p) => {
                p.reload(room);
                Ok(())
            }
            #[cfg(test)]
            Self::Probe(_) => Ok(()),
        }
    }
}

/// The room task's own view of the seat, the same for every kind.
struct Round {
    presence: Presence,
    phase: Phase,
    /// When the channel list last renewed the lease.
    renewed: Instant,
    /// What the channel list last said runs there.
    live: Option<Live>,
}
impl Round {
    fn state(&self, kind: &Kind) -> State {
        State {
            presence: self.presence.clone(),
            content: kind.content(),
            phase: self.phase,
        }
    }
}
enum Pass {
    Ended,
    Read(bool),
}
impl Room {
    async fn act(&self, mut action: Value) -> ResultWire<Value> {
        action["frame"] = json!(self.frame);
        let mut body = self.lease.clone();
        body["action"] = action;
        self.host.post("room", body).await
    }
    async fn leave(&self) -> ResultWire<()> {
        self.host
            .post("leave", self.lease.clone())
            .await
            .map(|_| ())
    }
    async fn open(&mut self, entry: &Entry, launch: Value) -> ResultWire<(Kind, State)> {
        if entry.page() {
            if launch["install"] != entry.install {
                return Err(INVALID);
            }
        } else if launch["install"] != entry.install
            || launch["permissions"] != json!([])
            || launch["embedHosts"] != json!([])
        {
            return Err(UNSUPPORTED);
        }
        let files = Files::of(&self.host.api, &launch).await?;
        let page = match entry.page() {
            true => Some(Page::from_launch(&self.host.api, &launch, &files)?),
            false => None,
        };
        self.files = Some(files);
        self.launch = launch;
        let listed = self.host.list(Some(&self.lease)).await?;
        if !listed.activities.iter().any(|e| e.running && e.same(entry)) {
            return Err(CHANGED);
        }
        self.live = listed.live;
        // A page opens its room itself. Until it does, you are inside alone
        // and the launch or the list says who hosts.
        if let Some(page) = page {
            let mut presence = Presence::default();
            presence.summarize(self.live.as_ref(), &self.host.me, self.personal);
            if self.live.is_none() && !self.personal {
                presence.host = self.launch["host"] == self.host.me;
            }
            let kind = Kind::Page(page::Run::new(page));
            let content = kind.content();
            let phase = Phase::Ready;
            return Ok((
                kind,
                State {
                    presence,
                    content,
                    phase,
                },
            ));
        }
        let mut kind = Kind::load(self, entry.kind().unwrap_or_default()).await?;
        let opened = self
            .act(json!({"op":"open","initialState":kind.initial()}))
            .await?;
        if opened["me"]["id"] != self.host.me {
            return Err(UNSUPPORTED);
        }
        self.push = opened["roomHub"] == true;
        kind.opened(self, &opened).await?;
        let mut presence = Presence::from_room(&opened)?;
        presence.summarize(self.live.as_ref(), &self.host.me, self.personal);
        if self.live.is_none() && !self.personal {
            presence.host = self.launch["host"] == self.host.me;
        }
        let content = kind.content();
        let phase = Phase::Ready;
        Ok((
            kind,
            State {
                presence,
                content,
                phase,
            },
        ))
    }
    /// One pass: a command, the lease now and then, and a read.
    async fn cycle(
        &self,
        kind: &mut Kind,
        round: &mut Round,
        cmd: Option<Input>,
        warning: &mut Option<&'static str>,
    ) -> ResultWire<Pass> {
        let check = matches!(cmd, Some(Input::Check));
        match cmd {
            Some(Input::End) => {
                // Validate the lease before ending even if this dialog was superseded.
                self.host.list(Some(&self.lease)).await?;
                match self
                    .host
                    .post("end", json!({"install":self.lease["install"]}))
                    .await
                {
                    Ok(_) => return Ok(Pass::Ended),
                    Err(NOT_HOST) => *warning = Some(NOT_HOST),
                    Err(e) => return Err(e),
                }
            }
            Some(other) => *warning = kind.play(other),
            None => {}
        }
        if let Some(lost) = kind.flush(self).await? {
            *warning = Some(lost);
        }
        // The list renews the lease for any kind, the way the web client
        // keeps a page alive that never reads its room.
        if check || round.renewed.elapsed() >= RENEW {
            round.renewed = Instant::now();
            let live = self.host.list(Some(&self.lease)).await?.live;
            if !self.personal {
                round.live = live;
            }
        }
        let (shown, mut presence) = if kind.reads() {
            let read = self.act(json!({"op":"read"})).await?;
            let (shown, note) = kind.read(self, &read).await?;
            if note.is_some() {
                *warning = note;
            }
            (shown, Presence::from_room(&read)?)
        } else {
            // A page reads its room itself: who it named last stays.
            let presence = Presence {
                offline: false,
                warning: None,
                ..round.presence.clone()
            };
            (false, presence)
        };
        presence.summarize(round.live.as_ref(), &self.host.me, self.personal);
        if round.live.is_none() && !self.personal {
            presence.host = round.presence.host;
        }
        let changed = shown || round.presence != presence;
        round.presence = presence;
        Ok(Pass::Read(changed))
    }
    /// What a refused request means: another device took the seat, the
    /// activity stopped, or the session lapsed. Only the last still leaves.
    async fn outcome(&self, error: &'static str) -> (&'static str, bool) {
        if error != ENDED {
            return (error, true);
        }
        let install = self.lease["install"].as_str().unwrap_or_default();
        let Ok(listed) = self.host.list(None).await else {
            return (ENDED, true);
        };
        let running = listed
            .activities
            .iter()
            .any(|e| e.install == install && e.running);
        let seated = if self.personal {
            running
        } else {
            listed.live.is_some_and(|live| {
                live.install == install && live.participants.contains(&self.host.me)
            })
        };
        if seated {
            (TAKEN, false)
        } else if !running {
            (STOPPED, false)
        } else {
            (ENDED, true)
        }
    }
    async fn run(
        mut self,
        id: String,
        channel: String,
        mut kind: Kind,
        presence: Presence,
        mut input: mpsc::Receiver<Input>,
        updates: mpsc::Sender<Event>,
    ) {
        let send = |view| {
            updates.send(Event::Chat(
                channel.clone(),
                ResultView::Activity(Box::new(view)),
            ))
        };
        let mut round = Round {
            presence,
            phase: Phase::Ready,
            renewed: Instant::now(),
            live: self.live.take(),
        };
        let mut lost: Option<Instant> = None;
        let (wake, mut updates_ready) = mpsc::channel(1);
        let subscription = self.watch(wake);
        tokio::pin!(subscription);
        // Only a pass moves the timer, so a page that calls more often than
        // it ticks never holds up the lease.
        let mut due = tokio::time::Instant::now() + TICK;
        let (reason, leave) = loop {
            let mut cmd = tokio::select! {
                _ = updates.closed() => break (ENDED, true),
                _ = &mut subscription => break (ENDED, true),
                Some(()) = updates_ready.recv() => None,
                cmd = input.recv() => match cmd {
                    None | Some(Input::Leave) => break (LEFT, true),
                    Some(cmd) => Some(cmd),
                },
                news = kind.news() => {
                    let Kind::Page(page) = &mut kind else { continue };
                    let shown = match page.hear(news, &self) {
                        None => continue,
                        Some(page::Change::Lost) => break self.outcome(ENDED).await,
                        Some(page::Change::Shown) => true,
                        Some(page::Change::Roster(room)) => {
                            let Ok(mut presence) = Presence::from_room(&room) else { continue };
                            presence.summarize(round.live.as_ref(), &self.host.me, self.personal);
                            if round.live.is_none() && !self.personal {
                                presence.host = round.presence.host;
                            }
                            presence.offline = round.presence.offline;
                            let changed = presence != round.presence;
                            round.presence = presence;
                            changed
                        }
                    };
                    if shown
                        && send(View::Update(id.clone(), Box::new(round.state(&kind))))
                            .await
                            .is_err()
                    {
                        break (ENDED, true);
                    }
                    continue;
                }
                _ = tokio::time::sleep_until(due) => None,
            };
            due = tokio::time::Instant::now() + TICK;
            let mut reloaded = false;
            if matches!(cmd, Some(Input::Reload)) {
                cmd = None;
                reloaded = true;
                // A page loads in the app; the room has nothing to load for it.
                if kind.reads() {
                    round.phase = Phase::Loading;
                    if send(View::Update(id.clone(), Box::new(round.state(&kind))))
                        .await
                        .is_err()
                    {
                        break (ENDED, true);
                    }
                }
                // A content that cannot load says why; the seat stays.
                round.phase = match kind.reload(&self).await {
                    Ok(()) => Phase::Ready,
                    Err(e) => Phase::Failed(e),
                };
            }
            let mut warning = None;
            let ends = matches!(cmd, Some(Input::End));
            match self.cycle(&mut kind, &mut round, cmd, &mut warning).await {
                Ok(Pass::Ended) => {
                    let _ = send(View::Closed(id, FINISHED)).await;
                    return;
                }
                Ok(Pass::Read(changed)) => {
                    let resumed = lost.take().is_some();
                    if changed || resumed || reloaded || warning.is_some() {
                        let mut shown = round.state(&kind);
                        shown.presence.warning = warning;
                        if send(View::Update(id.clone(), Box::new(shown)))
                            .await
                            .is_err()
                        {
                            break (ENDED, true);
                        }
                    }
                }
                // Keep the seat while the lease lasts; the timer retries.
                Err(e) if transient(e) => {
                    let since = *lost.get_or_insert_with(Instant::now);
                    if since.elapsed() >= GRACE {
                        break (LOST, false);
                    }
                    // The host waits to hear whether it ended.
                    if reloaded || ends || !round.presence.offline {
                        round.presence.offline = true;
                        if send(View::Update(id.clone(), Box::new(round.state(&kind))))
                            .await
                            .is_err()
                        {
                            break (ENDED, true);
                        }
                    }
                }
                Err(e) => break self.outcome(e).await,
            }
        };
        // A page's calls end with the room; its frame disconnects before the leave.
        let frame = match &kind {
            Kind::Page(p) => p.frame(),
            _ => None,
        };
        drop(kind);
        if leave && let Some(frame) = frame {
            page::disconnect(&self.host.api, &self.host.base, &self.lease, &frame).await;
        }
        let left = if leave { self.leave().await } else { Ok(()) };
        let _ = send(View::Closed(
            id,
            if left.is_err() && reason == LEFT {
                UNCONFIRMED
            } else {
                reason
            },
        ))
        .await;
    }
}
/// Failures that a working connection may undo within the lease.
fn transient(error: &str) -> bool {
    error == NETWORK || error == "Zbyt wiele żądań. Spróbuj ponownie później."
}

#[cfg(test)]
mod tests;
