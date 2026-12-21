//! A page: an HTML package that the app shows in its engine. The page reads
//! and writes its room itself through the app's bridge, as the web client's
//! frame does; the room task performs each call with the signed-in client,
//! keeps the lease, and learns who is inside from the page's own reads. The
//! page gets what the web's frame gets and never the account session.
use super::*;
use std::sync::Arc;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::task::JoinSet;

pub(super) const DOMAIN: &str =
    "Ta aktywność wymaga domeny aktywności, której aplikacja na komputer jeszcze nie obsługuje.";
/// Calls one page may have waiting or under way; more are refused at once.
const CALLS: usize = 32;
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
fn own_origin(api: &Api) -> &str {
    #[cfg(test)]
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
        let files = permissions.iter().any(|p| p == "storage.shared");
        Ok(Self {
            src: src.into(),
            origin: origin.to_owned(),
            files,
            gifs: false,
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

/// What a call found out that matters to the room task, from the page's
/// load it was made in.
pub(super) enum Heard {
    /// An open for this frame went out: the page's frame from now on.
    Opened(u32, String),
    /// A relayed open or read came back for a frame: who the room named, or
    /// the status it refused with.
    Room(u32, String, Result<Value, u16>),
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
                    heard: self.heard.0.clone(),
                };
                self.tasks.spawn(task.run(call));
                return None;
            }
            News::Heard(heard) => heard,
        };
        // What the page asked before its last reload is no longer its own.
        match heard {
            Heard::Opened(load, _) | Heard::Room(load, ..) if load != self.page.load => None,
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
            Some("filePut" | "fileGet") => {
                no(403, "This host keeps no shared files.", Some("unavailable"))
            }
            Some("gifSearch" | "gifLoad") => no(403, "GIFs are off here.", Some("unavailable")),
            _ => unknown(),
        }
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
