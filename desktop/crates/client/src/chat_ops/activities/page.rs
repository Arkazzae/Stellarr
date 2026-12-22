//! A page: an HTML package that the app shows in its engine. The page reads
//! and writes its room itself through the app's bridge, as the web client's
//! frame does; the room task performs each call with the signed-in client,
//! keeps the lease, and learns who is inside from the page's own reads. The
//! page gets what the web's frame gets and never the account session.
use super::*;
use data_encoding::BASE64;
use reqwest::header::CONTENT_TYPE;
use std::sync::Arc;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::task::JoinSet;

mod devices;
mod gif;
mod tiles;
pub use devices::{Device, DeviceAsk, DeviceWord, device_push, level_push, stop_push};
pub use tiles::Tile;

pub(super) const DOMAIN: &str =
    "Ta aktywność wymaga domeny aktywności, której aplikacja na komputer jeszcze nie obsługuje.";
/// Calls one page may have waiting or under way; more are refused at once.
const CALLS: usize = 32;
/// The largest shared file sent or fetched, as the server keeps them.
const FILE_BYTES: usize = 16 * 1024 * 1024;
/// The largest answer to a session call.
const ANSWER_BYTES: usize = 16 * 1024 * 1024;
/// Work on a body past this runs off the runtime's only thread.
const HEAVY: usize = 256 * 1024;

/// The facts the app needs to show a page.
#[derive(Clone, PartialEq, Eq)]
pub struct Page {
    /// The release's page on the instance's origin. It carries the launch's
    /// asset key, so Debug leaves it out.
    pub src: String,
    /// The instance's origin, `https://host[:port]`, where the host page is served.
    pub origin: String,
    pub permissions: Vec<String>,
    pub embed_hosts: Vec<String>,
    /// A new number after every reload: the page loads again from the start.
    pub load: u32,
    /// The room task answers shared files / GIFs for this page.
    pub files: bool,
    pub gifs: bool,
    /// GIPHY answered one of this page's GIF requests; the app owes GIPHY's mark.
    pub giphy: bool,
}
impl std::fmt::Debug for Page {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Page")
            .field("origin", &self.origin)
            .field("permissions", &self.permissions)
            .field("embed_hosts", &self.embed_hosts)
            .field("load", &self.load)
            .field("files", &self.files)
            .field("gifs", &self.gifs)
            .field("giphy", &self.giphy)
            .finish_non_exhaustive()
    }
}

/// The instance's origin, where it serves pages. Tests reach their server on
/// a loopback port while its answers name `https://chat.test`.
pub(super) fn own_origin(api: &Api) -> &str {
    #[cfg(any(test, feature = "fixtures"))]
    if api.origin.starts_with("http://127.0.0.1:") {
        return "https://chat.test";
    }
    &api.origin
}

/// A frame ID as the host page makes them, which the room takes.
fn frame_id(id: &str) -> bool {
    uuid::Uuid::parse_str(id).is_ok_and(|u| u.hyphenated().to_string() == id)
}

impl Page {
    /// The page a launch names. Only the instance's own `/_activity/` page
    /// is shown; an instance with a separate activity domain is refused.
    pub(super) fn from_launch(api: &Api, launch: &Value) -> ResultWire<Self> {
        let origin = own_origin(api);
        let base = url::Url::parse(origin).map_err(|_| INVALID)?;
        let raw = launch["src"]
            .as_str()
            .filter(|s| s.len() <= 2048)
            .ok_or(INVALID)?;
        let src = base.join(raw).map_err(|_| INVALID)?;
        if src.origin() != base.origin() {
            return Err(DOMAIN);
        }
        let key = src
            .path()
            .strip_prefix("/_activity/")
            .and_then(|p| p.strip_suffix("/index.html"));
        if !src.username().is_empty()
            || src.password().is_some()
            || src.query().is_some()
            || src.fragment().is_some()
            || !key.is_some_and(frame_id)
        {
            return Err(INVALID);
        }
        let strings = |key: &str, max: usize| -> ResultWire<Vec<String>> {
            Ok(launch[key]
                .as_array()
                .ok_or(INVALID)?
                .iter()
                .filter_map(Value::as_str)
                .filter(|s| !s.is_empty() && s.len() <= max)
                .take(64)
                .map(str::to_owned)
                .collect())
        };
        let permissions = strings("permissions", 64)?;
        let has = |name: &str| permissions.iter().any(|p| p == name);
        let (files, gifs) = (has("storage.shared"), has("media.gifs"));
        Ok(Self {
            src: src.into(),
            origin: origin.to_owned(),
            files,
            gifs,
            giphy: false,
            load: 0,
            embed_hosts: strings("embedHosts", 253)?,
            permissions,
        })
    }
}

/// The answer for `ToHelper::Reply`: ok, and the JSON text.
pub type Reply = Box<dyn FnOnce(bool, String) + Send>;
type Said = (bool, String);
fn no(status: u16, error: &str, code: Option<&str>) -> Said {
    let mut body = json!({"error": error, "status": status});
    if let Some(code) = code {
        body["code"] = json!(code);
    }
    (false, body.to_string())
}
fn unknown() -> Said {
    no(400, "Unknown request.", None)
}

/// A reply that runs exactly once: dropped unsent, it says the room ended.
struct Answer(Option<Reply>);
impl Answer {
    fn send(mut self, (ok, body): Said) {
        if let Some(reply) = self.0.take() {
            reply(ok, body)
        }
    }
}
impl Drop for Answer {
    fn drop(&mut self) {
        if let Some(reply) = self.0.take() {
            let (ok, body) = no(410, "The activity has ended.", Some("unavailable"));
            reply(ok, body)
        }
    }
}
/// One bridge request on its way to the room task, holding its place.
pub(super) struct Call {
    body: String,
    answer: Answer,
    _place: OwnedSemaphorePermit,
}

/// Hands a page's bridge requests to its room task. Cheap to clone; Send + Sync.
#[derive(Clone)]
pub struct Caller {
    calls: mpsc::Sender<Call>,
    places: Arc<Semaphore>,
}
impl std::fmt::Debug for Caller {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Caller").finish_non_exhaustive()
    }
}
impl Caller {
    fn new() -> (Self, mpsc::Receiver<Call>) {
        let (calls, receiver) = mpsc::channel(CALLS);
        let places = Arc::new(Semaphore::new(CALLS));
        (Self { calls, places }, receiver)
    }
    /// One bridge request (`FromHelper::Bridge` body). `reply` runs exactly once, on a runtime
    /// thread or at once: with a refusal when the room has ended or too many calls wait.
    pub fn call(&self, body: String, reply: Reply) {
        let answer = Answer(Some(reply));
        let Ok(place) = self.places.clone().try_acquire_owned() else {
            return answer.send(no(
                429,
                "Too many requests are waiting.",
                Some("rateLimited"),
            ));
        };
        // A room that ended took its receiver along: the answer says so as it drops.
        let _ = self.calls.try_send(Call {
            body,
            answer,
            _place: place,
        });
    }
}

/// A page's calls as a test takes them, without a room task.
#[cfg(any(test, feature = "fixtures"))]
pub struct Calls(mpsc::Receiver<Call>);
#[cfg(any(test, feature = "fixtures"))]
impl Calls {
    pub(super) fn new() -> (Caller, Self) {
        let (caller, calls) = Caller::new();
        (caller, Self(calls))
    }
    /// The next call waiting, if any.
    pub fn try_next(&mut self) -> Option<(String, Reply)> {
        let Call {
            body, mut answer, ..
        } = self.0.try_recv().ok()?;
        Some((body, answer.0.take()?))
    }
}

/// What a page asks of the app itself, which never reaches the room task.
#[derive(Clone, Debug, PartialEq)]
pub enum Local {
    Dock(DockAsk),
    /// A device, by the number the host page gave its question.
    Device(DeviceAsk, Device, u32),
    /// Every place the page has for a camera now.
    Tiles(Vec<Tile>),
}
/// What a page asks of the call dock over it (`session.shell.dock`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DockAsk {
    Hold,
    Release,
    Peek,
}
/// `{"kind":"shell","dock":"hold"|"release"|"peek"}` → Some(Local::Dock(..)), the
/// devices' requests and the cameras' places; anything else None.
pub fn local(body: &str) -> Option<Local> {
    // Every bridge request comes here first; a file's bytes are never parsed for it.
    let most = if body.starts_with(tiles::START) {
        tiles::LONGEST
    } else {
        256
    };
    if body.len() > most {
        return None;
    }
    let asked: Value = serde_json::from_str(body).ok()?;
    match asked["kind"].as_str()? {
        "shell" => {}
        "device" => return devices::asked(&asked),
        "tiles" => return tiles::asked(&asked),
        _ => return None,
    }
    Some(Local::Dock(match asked["dock"].as_str()? {
        "hold" => DockAsk::Hold,
        "release" => DockAsk::Release,
        "peek" => DockAsk::Peek,
        _ => return None,
    }))
}
/// The call dock as the app shows it, which the page may draw around.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DockState {
    pub fullscreen: bool,
    pub visible: bool,
    pub held: bool,
    pub height: u32,
}
/// What the app pushes to the host page (`ToHelper::Push` body) for the dock.
pub fn dock_push(state: DockState) -> String {
    let DockState {
        fullscreen,
        visible,
        held,
        height,
    } = state;
    json!({"shell":{"dock":{"fullscreen":fullscreen,"visible":visible,"held":held,"height":height}}})
        .to_string()
}
/// What the app pushes to the host page for the listener's game volume, 0–1.
pub fn volume_push(level: f32) -> String {
    let level = if level.is_finite() {
        level.clamp(0.0, 1.0)
    } else {
        1.0
    };
    json!({ "volume": level }).to_string()
}
/// The level a host page push tells, when it is [`volume_push`]'s.
pub fn volume_pushed(body: &str) -> Option<f32> {
    if !body.starts_with(r#"{"volume":"#) {
        return None;
    }
    let pushed: Value = serde_json::from_str(body).ok()?;
    let pushed = pushed.as_object().filter(|o| o.len() == 1)?;
    Some(pushed.get("volume")?.as_f64()? as f32)
}

/// What a call found out that matters to the room task, from the page's
/// load it was made in.
pub(super) enum Heard {
    /// An open for this frame went out: the page's frame from now on.
    Opened(u32, String),
    /// A relayed open or read came back for a frame: who the room named, or
    /// the status it refused with.
    Room(u32, String, Result<Value, u16>),
    /// GIPHY answered a GIF request.
    Giphy(u32),
}
/// A page's next call, or what one found out.
pub(super) enum News {
    Call(Call),
    Heard(Heard),
}
/// What the room task does about what a call found out.
pub(super) enum Change {
    /// Who is inside, from a newer read of the page's frame.
    Roster(Value),
    /// The room no longer takes the page's frame.
    Lost,
    /// The page now shows what GIPHY sent, so the app owes GIPHY's mark.
    Shown,
}

/// The page's side of the room task: its calls under way, the frame it
/// connected last and the roster version that frame named last.
pub(super) struct Run {
    pub(super) page: Page,
    caller: Caller,
    calls: mpsc::Receiver<Call>,
    heard: (mpsc::UnboundedSender<Heard>, mpsc::UnboundedReceiver<Heard>),
    frame: Option<String>,
    version: f64,
    tasks: JoinSet<()>,
    known: gif::Known,
}
impl Run {
    pub(super) fn new(page: Page) -> Self {
        let (caller, calls) = Caller::new();
        Self {
            page,
            caller,
            calls,
            heard: mpsc::unbounded_channel(),
            frame: None,
            version: -1.0,
            tasks: JoinSet::new(),
            known: gif::Known::default(),
        }
    }
    pub(super) fn caller(&self) -> Caller {
        self.caller.clone()
    }
    /// The frame the page connected last, which a leave disconnects.
    pub(super) fn frame(&self) -> Option<String> {
        self.frame.clone()
    }
    pub(super) async fn news(&mut self) -> News {
        tokio::select! {
            Some(call) = self.calls.recv() => News::Call(call),
            Some(heard) = self.heard.1.recv() => News::Heard(heard),
        }
    }
    /// Starts a call, which the room task never waits for, or takes in
    /// what one found out.
    pub(super) fn hear(&mut self, news: News, room: &Room) -> Option<Change> {
        let heard = match news {
            News::Call(call) => {
                while self.tasks.try_join_next().is_some() {}
                let task = Task {
                    api: room.host.api.clone(),
                    base: room.host.base.clone(),
                    lease: room.lease.clone(),
                    load: self.page.load,
                    files: self.page.files,
                    gifs: self.page.gifs,
                    known: self.known.clone(),
                    heard: self.heard.0.clone(),
                };
                self.tasks.spawn(task.run(call));
                return None;
            }
            News::Heard(heard) => heard,
        };
        // What the page asked before its last reload is no longer its own.
        match heard {
            Heard::Opened(load, _) | Heard::Room(load, ..) | Heard::Giphy(load)
                if load != self.page.load =>
            {
                None
            }
            Heard::Giphy(_) if self.page.giphy => None,
            Heard::Giphy(_) => {
                self.page.giphy = true;
                Some(Change::Shown)
            }
            Heard::Opened(_, frame) => {
                if self.frame.as_ref() != Some(&frame) {
                    self.version = -1.0;
                }
                self.frame = Some(frame);
                None
            }
            Heard::Room(_, frame, _) if self.frame.as_ref() != Some(&frame) => None,
            Heard::Room(_, _, Err(status)) => {
                matches!(status, 401 | 403 | 404 | 410).then_some(Change::Lost)
            }
            Heard::Room(_, _, Ok(room)) => {
                let version = room["version"].as_f64()?;
                if version <= self.version || !room["participants"].is_array() {
                    return None;
                }
                self.version = version;
                Some(Change::Roster(room))
            }
        }
    }
    /// The page loads again from the start in a new frame. The old frame's
    /// calls stop and the room hears that it disconnected.
    pub(super) fn reload(&mut self, room: &Room) {
        self.page.load = self.page.load.wrapping_add(1);
        self.page.giphy = false;
        self.version = -1.0;
        self.tasks.abort_all();
        if let Some(frame) = self.frame.take() {
            let (api, base, lease) = (
                room.host.api.clone(),
                room.host.base.clone(),
                room.lease.clone(),
            );
            tokio::spawn(async move { disconnect(&api, &base, &lease, &frame).await });
        }
    }
}

/// Tells the room a frame went away, as the web's frame host does on teardown.
pub(super) async fn disconnect(api: &Api, base: &str, lease: &Value, frame: &str) {
    let mut body = lease.clone();
    body["action"] = json!({"op":"disconnect","frame":frame});
    let _ = api
        .session(api.client.post(format!("{base}/room")))
        .json(&body)
        .send()
        .await;
}

/// Runs `work` here when the body is small, else on the blocking pool.
async fn heavy<T: Send + 'static>(
    size: usize,
    work: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    if size <= HEAVY {
        Some(work())
    } else {
        tokio::task::spawn_blocking(work).await.ok()
    }
}
enum Short {
    Over,
    Broken,
}
/// A response's body, read no further than `max`.
async fn capped(mut response: reqwest::Response, max: usize) -> Result<Vec<u8>, Short> {
    if response.content_length().is_some_and(|n| n > max as u64) {
        return Err(Short::Over);
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| Short::Broken)? {
        if bytes.len() + chunk.len() > max {
            return Err(Short::Over);
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}
/// The text of a refused request's body, which is short.
async fn refusal_text(response: reqwest::Response) -> String {
    capped(response, 64 * 1024)
        .await
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default()
}

/// One call under way, with what it needs of the room and nothing more.
struct Task {
    api: Api,
    base: String,
    lease: Value,
    load: u32,
    files: bool,
    gifs: bool,
    known: gif::Known,
    heard: mpsc::UnboundedSender<Heard>,
}
impl Task {
    async fn run(self, call: Call) {
        let Call { body, answer, .. } = call;
        answer.send(self.answer(body).await);
    }
    async fn answer(&self, body: String) -> Said {
        let parsed = heavy(body.len(), move || {
            serde_json::from_str::<Value>(&body).ok()
        })
        .await;
        let Some(Some(asked)) = parsed else {
            return unknown();
        };
        match asked["kind"].as_str() {
            Some("call") => self.call(asked).await,
            Some("filePut" | "fileGet") if !self.files => {
                no(403, "This host keeps no shared files.", Some("unavailable"))
            }
            Some("filePut") => self.put(asked).await,
            Some("fileGet") => self.get(asked).await,
            Some("gifSearch" | "gifLoad") if !self.gifs => {
                no(403, "GIFs are unavailable here.", Some("unavailable"))
            }
            Some("gifSearch") => self.gif(gif::search(&self.api, &self.known, &asked).await),
            Some("gifLoad") => self.gif(gif::load(&self.api, &self.known, &asked).await),
            _ => unknown(),
        }
    }
    /// A GIF request's answer; one GIPHY gave owes GIPHY's mark.
    fn gif(&self, answer: Result<(String, bool), gif::Failure>) -> Said {
        match answer {
            Ok((text, giphy)) => {
                if giphy {
                    let _ = self.heard.send(Heard::Giphy(self.load));
                }
                (true, text)
            }
            Err((code, error)) => no(gif::status(code), error, Some(code)),
        }
    }
    fn lease(&self, name: &str) -> &str {
        self.lease[name].as_str().unwrap_or_default()
    }

    /// The frame's session call, as the web's frame host relays it: the
    /// lease goes beside the action, which is the page's own.
    async fn call(&self, mut asked: Value) -> Said {
        let input = asked["input"].take();
        let op = input["op"]
            .as_str()
            .filter(|op| {
                !op.is_empty() && op.len() <= 32 && op.bytes().all(|b| b.is_ascii_graphic())
            })
            .map(str::to_owned);
        let frame = input["frame"]
            .as_str()
            .filter(|f| frame_id(f))
            .map(str::to_owned);
        let (Some(op), Some(frame)) = (op, frame) else {
            return unknown();
        };
        // The dock is the app's, so this never reaches the session.
        if op == "shell" {
            return no(400, "Unknown session operation.", None);
        }
        let watched = op == "open" || op == "read";
        if op == "open" {
            let _ = self.heard.send(Heard::Opened(self.load, frame.clone()));
        }
        let mut body = self.lease.clone();
        body["action"] = input;
        let sent = self
            .api
            .session(self.api.client.post(format!("{}/room", self.base)))
            .json(&body)
            .send()
            .await;
        let Ok(response) = sent else {
            return no(0, "The activities request got no answer.", None);
        };
        let status = response.status().as_u16();
        if !response.status().is_success() {
            if watched {
                let _ = self.heard.send(Heard::Room(self.load, frame, Err(status)));
            }
            return failure(response, op == "storage").await;
        }
        let Ok(bytes) = capped(response, ANSWER_BYTES).await else {
            return no(0, "The activities request got no answer.", None);
        };
        let parsed = heavy(bytes.len(), move || {
            let value = serde_json::from_slice::<Value>(&bytes).ok();
            (value, bytes)
        })
        .await;
        let Some((Some(value @ Value::Object(_)), bytes)) = parsed else {
            return (true, "{}".into());
        };
        if watched {
            let room = json!({"version":value["version"],"participants":value["participants"]});
            let _ = self.heard.send(Heard::Room(self.load, frame, Ok(room)));
        }
        (
            true,
            String::from_utf8(bytes).unwrap_or_else(|_| "{}".into()),
        )
    }

    /// Sends a shared file's bytes, as `httpFiles` does.
    async fn put(&self, mut asked: Value) -> Said {
        let field = |k: &str| {
            asked[k]
                .as_str()
                .filter(|s| s.len() <= 1024)
                .map(str::to_owned)
        };
        let (Some(scope), Some(name), Some(kind), Some(frame)) = (
            field("scope"),
            field("name"),
            field("type"),
            field("frame").filter(|f| frame_id(f)),
        ) else {
            return no(400, "Expected a file.", Some("failed"));
        };
        let Value::String(data) = asked["data"].take() else {
            return no(400, "Expected a file.", Some("failed"));
        };
        let too_large = || no(413, "The file is larger than 16 MiB.", Some("tooLarge"));
        if data.len() > FILE_BYTES.div_ceil(3) * 4 {
            return too_large();
        }
        let decoded = heavy(data.len(), move || BASE64.decode(data.as_bytes()).ok()).await;
        let Some(Some(bytes)) = decoded else {
            return no(400, "Expected a file.", Some("failed"));
        };
        if bytes.len() > FILE_BYTES {
            return too_large();
        }
        let sent = self
            .api
            .session(self.api.client.post(format!("{}/storage/files", self.base)))
            .query(&[("scope", scope), ("name", name), ("type", kind)])
            .header("X-Stellarr-Install", self.lease("install"))
            .header("X-Stellarr-Access", self.lease("access"))
            .header("X-Stellarr-Frame", frame)
            .header(CONTENT_TYPE, "application/octet-stream")
            .timeout(TRANSFER_TIMEOUT)
            .body(bytes)
            .send()
            .await;
        match sent {
            Err(_) => no(0, "The file was not sent.", Some("failed")),
            Ok(r) if !r.status().is_success() => refused(r).await,
            Ok(r) => match capped(r, 64 * 1024).await {
                Ok(b) if serde_json::from_slice::<Value>(&b).is_ok_and(|v| v.is_object()) => {
                    (true, String::from_utf8(b).unwrap_or_else(|_| "{}".into()))
                }
                _ => no(0, "The file was not kept.", Some("failed")),
            },
        }
    }

    /// Fetches a shared file's bytes and the type the server keeps with them.
    async fn get(&self, asked: Value) -> Said {
        let field = |k: &str| asked[k].as_str().filter(|s| s.len() <= 1024);
        let (Some(scope), Some(file), Some(frame)) = (
            field("scope"),
            field("file"),
            field("frame").filter(|f| frame_id(f)),
        ) else {
            return no(404, "No such file.", Some("notFound"));
        };
        let body = json!({
            "install": self.lease["install"], "access": self.lease["access"],
            "action": {"call":"fileGet","scope":scope,"file":file,"frame":frame}
        });
        let sent = self
            .api
            .session(self.api.client.post(format!("{}/storage/file", self.base)))
            .json(&body)
            .timeout(TRANSFER_TIMEOUT)
            .send()
            .await;
        let response = match sent {
            Err(_) => return no(0, "The file did not load.", Some("failed")),
            Ok(r) if !r.status().is_success() => return refused(r).await,
            Ok(r) => r,
        };
        let kind = response
            .headers()
            .get("x-stellarr-file-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_owned();
        match capped(response, FILE_BYTES).await {
            Err(Short::Over) => no(413, "The file is larger than 16 MiB.", Some("tooLarge")),
            Err(Short::Broken) => no(0, "The file did not load.", Some("failed")),
            Ok(bytes) => {
                let text = heavy(bytes.len(), move || {
                    json!({"type": kind, "data": BASE64.encode(&bytes)}).to_string()
                })
                .await;
                match text {
                    Some(text) => (true, text),
                    None => no(0, "The file did not load.", Some("failed")),
                }
            }
        }
    }
}

/// A refused session call as the web's `failure()` words it: a problem's
/// title when it names a code, else the body; the code only for storage.
async fn failure(response: reqwest::Response, storage: bool) -> Said {
    let status = response.status().as_u16();
    let text = refusal_text(response).await;
    let problem: Value = serde_json::from_str(&text).unwrap_or_default();
    let code = problem["code"].as_str();
    let error = match (code, problem["title"].as_str()) {
        (Some(_), Some(title)) => title,
        _ => &text,
    };
    let fallback = format!("Activity request failed ({status}).");
    no(
        status,
        if error.is_empty() { &fallback } else { error },
        code.filter(|_| storage),
    )
}
/// A refused file transfer as `shared-files.js` words it: the problem's
/// detail or title and its code, or the code the server put in a header.
async fn refused(response: reqwest::Response) -> Said {
    let status = response.status().as_u16();
    let header = response
        .headers()
        .get("x-stellarr-code")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let text = refusal_text(response).await;
    let problem: Option<Value> = serde_json::from_str(&text).ok();
    let said = |k: &str| {
        problem
            .as_ref()
            .and_then(|p| p[k].as_str())
            .filter(|s| !s.is_empty())
    };
    let code = said("code").map(str::to_owned).or(header);
    let message: String = said("detail")
        .or_else(|| said("title"))
        .unwrap_or(&text)
        .chars()
        .take(512)
        .collect();
    no(
        status,
        if message.is_empty() {
            "The transfer failed."
        } else {
            &message
        },
        code.as_deref(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc as sync;

    #[test]
    fn the_app_answers_the_dock_itself() {
        for (asked, dock) in [
            ("hold", DockAsk::Hold),
            ("release", DockAsk::Release),
            ("peek", DockAsk::Peek),
        ] {
            let body = json!({"kind":"shell","dock":asked}).to_string();
            assert_eq!(local(&body), Some(Local::Dock(dock)));
        }
        let long = json!({"kind":"shell","dock":"hold","pad":"x".repeat(300)}).to_string();
        for other in [
            r#"{"kind":"shell","dock":"open"}"#,
            r#"{"kind":"call","input":{"op":"shell","dock":"hold"}}"#,
            "shell",
            &long,
        ] {
            assert_eq!(local(other), None, "{other}");
        }
        let state = DockState {
            fullscreen: true,
            visible: true,
            held: false,
            height: 72,
        };
        let pushed: Value = serde_json::from_str(&dock_push(state)).unwrap();
        assert_eq!(
            pushed,
            json!({"shell":{"dock":{"fullscreen":true,"visible":true,"held":false,"height":72}}})
        );
        let volume = |level| serde_json::from_str::<Value>(&volume_push(level)).unwrap();
        assert_eq!(volume(0.5), json!({"volume":0.5}));
        assert_eq!(volume(3.0), json!({"volume":1.0}));
        assert_eq!(volume(-1.0), json!({"volume":0.0}));
        for level in [0.0, 0.35, 1.0] {
            assert_eq!(volume_pushed(&volume_push(level)), Some(level));
        }
        assert_eq!(volume_pushed(&dock_push(state)), None);
        assert_eq!(volume_pushed(r#"{"volume":1,"other":2}"#), None);
        assert_eq!(volume_pushed(r#"{"volume":"loud"}"#), None);
    }

    #[test]
    fn every_call_is_answered_once() {
        let (tx, rx) = sync::channel();
        let reply = || -> Reply {
            let tx = tx.clone();
            Box::new(move |ok, body: String| tx.send((ok, body)).unwrap())
        };
        let status = |(ok, body): (bool, String)| {
            assert!(!ok);
            serde_json::from_str::<Value>(&body).unwrap()["status"].clone()
        };
        let (caller, mut calls) = Calls::new();
        // A test takes what waits and answers it itself.
        caller.call("{}".into(), reply());
        let (body, answer) = calls.try_next().unwrap();
        assert_eq!(body, "{}");
        answer(true, "{}".into());
        assert_eq!(rx.try_recv().unwrap(), (true, "{}".to_owned()));
        // Past the limit a call is refused at once.
        for _ in 0..CALLS {
            caller.call("{}".into(), reply());
        }
        assert!(rx.try_recv().is_err());
        caller.call("{}".into(), reply());
        assert_eq!(status(rx.try_recv().unwrap()), 429);
        // A room that ends answers what still waits, and whatever comes later.
        drop(calls);
        let ended: Vec<_> = rx.try_iter().map(status).collect();
        assert_eq!(ended, vec![json!(410); CALLS]);
        caller.call("{}".into(), reply());
        assert_eq!(status(rx.try_recv().unwrap()), 410);
    }
}
