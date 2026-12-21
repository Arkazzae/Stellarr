//! A room runs only while its dialog owns the command sender. Access tokens
//! and frame IDs never enter the view, logs, or persistent storage.
use super::*;
use crate::Event;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;
mod quiz;
mod stream;
pub use quiz::Board;
use quiz::Quiz;

const UNSUPPORTED: &str = "Ta wersja aktywności nie obsługuje natywnego quizu.";
const ENDED: &str = "Sesja wygasła lub utracono dostęp do aktywności.";
const CHANGED: &str = "Katalog się zmienił. Odśwież i wybierz aktywność ponownie.";
const RUNNING: &str = "Na kanale trwa inna aktywność.";
const FULL: &str = "Wszystkie miejsca są zajęte.";
const NOT_HOST: &str = "Tylko prowadzący może zakończyć grę.";
pub const LEFT: &str = "Opuszczono aktywność.";
pub const FINISHED: &str = "Zakończono aktywność.";
pub const TAKEN: &str = "Twoje miejsce przejęło inne urządzenie.";
pub const STOPPED: &str = "Aktywność została zakończona.";
pub const LOST: &str = "Połączenie zerwane. Miejsce w aktywności wygasło.";
const UNCONFIRMED: &str = "Nie potwierdzono wyjścia. Sesja wygaśnie.";
/// A lost connection keeps the seat this long, under the server's 60 s lease.
/// Tests wait a few seconds instead.
const GRACE: Duration = Duration::from_secs(if cfg!(test) { 4 } else { 45 });
/// Kinds this client renders without a browser. See desktop/docs/activities.md.
const KINDS: [&str; 1] = ["quiz-v1"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    List(String),
    Launch(String, Box<Entry>),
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
}
/// Why a package can or cannot run here, decided before any launch request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Support {
    Ready,
    /// The manifest leaves out desktop devices.
    Device,
    /// No `[native:<kind>]` declaration: the package is HTML and JavaScript.
    Undeclared,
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
            Self::Undeclared => "Ta aktywność działa tylko w kliencie WWW.",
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
            return Support::Undeclared;
        }
        let Some(kind) = self.kind() else {
            return Support::Invalid;
        };
        if !KINDS.contains(&kind) {
            return Support::Unknown;
        }
        if !self.permissions.is_empty()
            || !self
                .categories
                .as_ref()
                .is_some_and(|c| c.iter().any(|k| k == "quiz"))
            || uuid::Uuid::parse_str(&self.install).is_err()
        {
            return Support::Invalid;
        }
        Support::Ready
    }
    pub fn native(&self) -> bool {
        self.support() == Support::Ready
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
/// What one kind of activity shows. A rendered package frame would be
/// another kind beside the quiz, under the same presence and bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Content {
    Quiz(Board),
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct State {
    pub presence: Presence,
    pub content: Content,
}
impl State {
    pub fn quiz(&self) -> Option<&Board> {
        match &self.content {
            Content::Quiz(b) => Some(b),
        }
    }
}
#[derive(Debug)]
pub enum View {
    Catalogue(String, Library),
    Playing(String, Handle, Box<State>),
    Update(String, Box<State>),
    Closed(String, &'static str),
    /// A list or launch for this place, and that install, failed.
    Refused(String, Option<String>, &'static str),
}
#[derive(Debug)]
pub enum Input {
    Answer(u64, usize),
    Restart(u64),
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
}
impl Handle {
    pub fn submit(&self, input: Input) -> bool {
        self.sender.try_send(input).is_ok()
    }
    #[cfg(any(test, feature = "fixtures"))]
    pub fn fixture(id: &str, install: &str, title: &str) -> (Self, mpsc::Receiver<Input>) {
        let (sender, receiver) = mpsc::channel(4);
        let handle = Self {
            id: id.into(),
            install: install.into(),
            title: title.into(),
            sender,
        };
        (handle, receiver)
    }
}
struct Host {
    api: Api,
    base: String,
    me: String,
}
impl Host {
    async fn post(&self, path: &str, data: Value) -> ResultWire<Value> {
        let request = self
            .api
            .session(self.api.client.post(format!("{}/{path}", self.base)))
            .json(&data);
        let response = request.send().await.map_err(|_| NETWORK)?;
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
    let (place, install) = match &request {
        Request::List(p) => (p.clone(), None),
        Request::Launch(p, e) => (p.clone(), Some(e.install.clone())),
    };
    match launch(api, scope, request, updates).await {
        Err(crate::SESSION) => Err(crate::SESSION),
        Err(error) => Ok(View::Refused(place, install, error)),
        Ok(view) => Ok(view),
    }
}
async fn launch(
    api: &Api,
    scope: &stellarr_cache::Scope,
    request: Request,
    updates: mpsc::Sender<Event>,
) -> ResultWire<View> {
    if !api.origin.starts_with("https://") && !cfg!(test) {
        return Err("Katalog aktywności wymaga HTTPS.");
    }
    let place = match &request {
        Request::List(p) | Request::Launch(p, _) => p.clone(),
    };
    if place != "personal" && uuid::Uuid::parse_str(&place).is_err() {
        return Err(INVALID);
    }
    // An undeclared package is refused here, before any request.
    if let Request::Launch(_, entry) = &request
        && !entry.native()
    {
        return Err(entry.support().reason());
    }
    let host = Host {
        api: api.clone(),
        base: format!("{}/api/activities/{place}", api.origin),
        me: scope.user_id.clone(),
    };
    let catalogue = host.list(None).await?;
    let Request::Launch(_, entry) = request else {
        return Ok(View::Catalogue(place, catalogue));
    };
    let Some(entry) = catalogue.activities.iter().find(|e| e.same(&entry)) else {
        return Err(CHANGED);
    };
    if !entry.native() {
        return Err(entry.support().reason());
    }
    if let Some(live) = &catalogue.live {
        if live.install != entry.install {
            return Err(RUNNING);
        }
        if live.full(&host.me) {
            return Err(FULL);
        }
    }
    let launch = host
        .post(
            "launch",
            json!({"install":entry.install,"device":"desktop"}),
        )
        .await?;
    let lease = json!({"install":launch["install"],"access":launch["access"]});
    let mut room = Room {
        push: false,
        place: place.clone(),
        host,
        lease,
        frame: crate::new_message_id(),
        personal: place == "personal",
        live: None,
    };
    let (game, state) = match room.open(entry, &launch).await {
        Ok(pair) => pair,
        Err(error) => {
            let _ = room.leave().await;
            return Err(error);
        }
    };
    let (sender, receiver) = mpsc::channel(1);
    let id = crate::new_message_id();
    let handle = Handle {
        id: id.clone(),
        install: entry.install.clone(),
        title: entry.name.clone(),
        sender,
    };
    tokio::spawn(room.run(
        id,
        scope.channel_id.clone(),
        game,
        state.clone(),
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
    frame: String,
    personal: bool,
    /// What the channel list last said runs there.
    live: Option<Live>,
}
/// The room task's own copy of the round and what it still owes the server.
struct Round {
    board: Board,
    presence: Presence,
    sequence: u64,
    checks: u32,
    /// A write whose answer was lost; sent again with the same sequence.
    pending: Option<Value>,
    /// What the channel list last said runs there.
    live: Option<Live>,
}
impl Round {
    fn state(&self) -> State {
        State {
            presence: self.presence.clone(),
            content: Content::Quiz(self.board.clone()),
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
    async fn open(&mut self, entry: &Entry, launch: &Value) -> ResultWire<(Quiz, State)> {
        if launch["install"] != entry.install
            || launch["permissions"] != json!([])
            || launch["embedHosts"] != json!([])
        {
            return Err(UNSUPPORTED);
        }
        let listed = self.host.list(Some(&self.lease)).await?;
        if !listed.activities.iter().any(|e| e.running && e.same(entry)) {
            return Err(CHANGED);
        }
        self.live = listed.live;
        let quiz = Quiz::load(self, launch, &entry.install).await?;
        let opened = self
            .act(json!({"op":"open","initialState":{"answers":[]}}))
            .await?;
        if opened["authority"] != "shared" || opened["me"]["id"] != self.host.me {
            return Err(UNSUPPORTED);
        }
        self.push = opened["roomHub"] == true;
        let board = quiz.board(&opened, self.best().await?)?;
        let mut presence = Presence::from_room(&opened)?;
        presence.summarize(self.live.as_ref(), &self.host.me, self.personal);
        if self.live.is_none() && !self.personal {
            presence.host = launch["host"] == self.host.me;
        }
        let content = Content::Quiz(board);
        Ok((quiz, State { presence, content }))
    }
    async fn best(&self) -> ResultWire<usize> {
        let save = self.act(json!({"op":"loadProgress"})).await?;
        best_score(&save)
    }
    async fn save(&self, score: usize) -> ResultWire<usize> {
        let save = self.act(json!({"op":"loadProgress"})).await?;
        let best = best_score(&save)?;
        if score <= best {
            return Ok(best);
        }
        self.act(
            json!({"op":"saveProgress","expected":save["revision"],"data":{"quizBest":score}}),
        )
        .await?;
        Ok(score)
    }
    /// One pass: a command, a host check now and then, and a read.
    async fn cycle(
        &self,
        quiz: &Quiz,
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
            Some(command @ (Input::Answer(..) | Input::Restart(_))) if round.pending.is_none() => {
                round.sequence += 1;
                match round.board.apply(command) {
                    Some(answers) => {
                        round.pending = Some(json!({
                            "op": "write", "sequence": round.sequence,
                            "expected": round.board.revision, "patch": {"answers": answers}
                        }))
                    }
                    None => *warning = Some("Pytanie już się zmieniło."),
                }
            }
            _ => {}
        }
        if let Some(action) = round.pending.clone() {
            let written = self.act(action).await?;
            round.pending = None;
            if written["conflict"] == true {
                *warning = Some("Ktoś odpowiedział wcześniej.");
            }
        }
        round.checks += 1;
        if !self.personal && (round.checks >= 4 || check) {
            round.checks = 0;
            round.live = self.host.list(Some(&self.lease)).await?.live;
        }
        let read = self.act(json!({"op":"read"})).await?;
        let mut next = quiz.board(&read, round.board.best)?;
        let mut presence = Presence::from_room(&read)?;
        presence.summarize(round.live.as_ref(), &self.host.me, self.personal);
        if round.live.is_none() && !self.personal {
            presence.host = round.presence.host;
        }
        if next.finished() && next.revision != round.board.revision {
            match self.save(next.score).await {
                Ok(best) => next.best = best,
                Err(_) => *warning = Some("Nie zapisano rekordu."),
            }
        }
        let changed = round.board != next || round.presence != presence;
        round.board = next;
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
        quiz: Quiz,
        state: State,
        mut input: mpsc::Receiver<Input>,
        updates: mpsc::Sender<Event>,
    ) {
        let send = |view| {
            updates.send(Event::Chat(
                channel.clone(),
                ResultView::Activity(Box::new(view)),
            ))
        };
        let Content::Quiz(board) = state.content;
        let mut round = Round {
            board,
            presence: state.presence,
            sequence: 0,
            checks: 0,
            pending: None,
            live: self.live.take(),
        };
        let mut lost: Option<Instant> = None;
        let (wake, mut updates_ready) = mpsc::channel(1);
        let subscription = self.watch(wake);
        tokio::pin!(subscription);
        let (reason, leave) = loop {
            let cmd = tokio::select! {
                _ = updates.closed() => break (ENDED, true),
                _ = &mut subscription => break (ENDED, true),
                Some(()) = updates_ready.recv() => None,
                cmd = input.recv() => match cmd {
                    None | Some(Input::Leave) => break (LEFT, true),
                    Some(cmd) => Some(cmd),
                },
                _ = tokio::time::sleep(Duration::from_secs(2)) => None,
            };
            let mut warning = None;
            match self.cycle(&quiz, &mut round, cmd, &mut warning).await {
                Ok(Pass::Ended) => {
                    let _ = send(View::Closed(id, FINISHED)).await;
                    return;
                }
                Ok(Pass::Read(changed)) => {
                    let resumed = lost.take().is_some();
                    if changed || resumed || warning.is_some() {
                        let mut shown = round.state();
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
                    if !round.presence.offline {
                        round.presence.offline = true;
                        if send(View::Update(id.clone(), Box::new(round.state())))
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
fn best_score(save: &Value) -> ResultWire<usize> {
    if save["revision"].as_u64().is_none() {
        return Err(INVALID);
    }
    if save["data"].is_null() {
        return Ok(0);
    }
    if save["data"].as_object().is_none_or(|o| o.len() != 1) {
        return Err(UNSUPPORTED);
    }
    save["data"]["quizBest"]
        .as_u64()
        .filter(|v| *v <= 64)
        .map(|v| v as usize)
        .ok_or(UNSUPPORTED)
}

#[cfg(test)]
mod tests;
