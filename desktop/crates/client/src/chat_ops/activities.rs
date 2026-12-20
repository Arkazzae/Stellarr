//! A room runs only while its dialog owns the command sender. Access tokens
//! and frame IDs never enter the view, logs, or persistent storage.
use super::*;
use crate::Event;
use tokio::sync::mpsc;
mod quiz;
mod stream;
pub use quiz::Board;
use quiz::Quiz;

const UNSUPPORTED: &str = "Ta wersja aktywności nie obsługuje natywnego quizu.";
const ENDED: &str = "Sesja wygasła lub utracono dostęp do aktywności.";
const CHANGED: &str = "Katalog się zmienił. Odśwież i wybierz aktywność ponownie.";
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
impl Entry {
    pub fn native(&self) -> bool {
        self.description.starts_with("[native:quiz-v1] ")
            && self.supported
            && self.permissions.is_empty()
            && self
                .categories
                .as_ref()
                .is_some_and(|c| c.iter().any(|k| k == "quiz"))
            && uuid::Uuid::parse_str(&self.install).is_ok()
    }
}
#[derive(Debug, Deserialize, Clone, PartialEq, Eq)]
pub struct Author {
    pub name: String,
}
#[derive(Debug, Deserialize, Clone)]
pub struct Live {
    pub install: String,
    pub participants: Vec<String>,
    pub host: String,
}
#[derive(Debug, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Library {
    pub activities: Vec<Entry>,
    pub live: Option<Live>,
    pub voice_only: Vec<String>,
    pub owner: Option<Author>,
}
#[derive(Debug)]
pub enum View {
    Catalogue(String, Library),
    Playing(String, Handle, Board),
    Update(String, Board),
    Closed(String, &'static str),
}
#[derive(Debug)]
pub enum Input {
    Answer(u64, usize),
    Restart(u64),
    Leave,
    End,
}
#[derive(Debug)]
pub struct Handle {
    pub id: String,
    sender: mpsc::Sender<Input>,
}
impl Handle {
    pub fn submit(&self, input: Input) -> bool {
        self.sender.try_send(input).is_ok()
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
                    Some("full") => "Wszystkie miejsca są zajęte.",
                    Some("activity-running") => "Na kanale trwa inna aktywność.",
                    Some("unsupported-device") => UNSUPPORTED,
                    Some("not-host") => "Tylko prowadzący może zakończyć grę.",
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
pub(super) async fn execute(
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
    let host = Host {
        api: api.clone(),
        base: format!("{}/api/activities/{place}", api.origin),
        me: scope.user_id.clone(),
    };
    let catalogue = host.list(None).await?;
    let Request::Launch(_, entry) = request else {
        return Ok(View::Catalogue(place, catalogue));
    };
    if !entry.native()
        || !catalogue.activities.contains(&entry)
        || catalogue
            .live
            .as_ref()
            .is_some_and(|l| l.install != entry.install)
    {
        return Err(CHANGED);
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
    };
    let (game, board) = match room.open(&entry, &launch).await {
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
        sender,
    };
    tokio::spawn(room.run(
        id,
        scope.channel_id.clone(),
        game,
        board.clone(),
        receiver,
        updates,
    ));
    Ok(View::Playing(place, handle, board))
}

struct Room {
    push: bool,
    place: String,
    host: Host,
    lease: Value,
    frame: String,
    personal: bool,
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
    async fn open(&mut self, entry: &Entry, launch: &Value) -> ResultWire<(Quiz, Board)> {
        if launch["install"] != entry.install
            || launch["permissions"] != json!([])
            || launch["embedHosts"] != json!([])
        {
            return Err(UNSUPPORTED);
        }
        let mut expected = entry.clone();
        expected.running = true;
        if !self
            .host
            .list(Some(&self.lease))
            .await?
            .activities
            .contains(&expected)
        {
            return Err(CHANGED);
        }
        let quiz = Quiz::load(self, launch, &entry.install).await?;
        let opened = self
            .act(json!({"op":"open","initialState":{"answers":[]}}))
            .await?;
        if opened["authority"] != "shared" || opened["me"]["id"] != self.host.me {
            return Err(UNSUPPORTED);
        }
        self.push = opened["roomHub"] == true;
        let board = quiz.board(&opened, launch["host"] == self.host.me, self.best().await?)?;
        Ok((quiz, board))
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
    async fn run(
        self,
        id: String,
        channel: String,
        quiz: Quiz,
        mut board: Board,
        mut input: mpsc::Receiver<Input>,
        updates: mpsc::Sender<Event>,
    ) {
        let send = |view| {
            updates.send(Event::Chat(
                channel.clone(),
                ResultView::Activity(Box::new(view)),
            ))
        };
        let mut sequence = 0u64;
        let mut checks = 0;
        let (wake, mut updates_ready) = mpsc::channel(1);
        let subscription = self.watch(wake);
        tokio::pin!(subscription);
        let reason = loop {
            let cmd = tokio::select! {
                _ = updates.closed() => break ENDED,
                _ = &mut subscription => break ENDED,
                Some(()) = updates_ready.recv() => None,
                cmd = input.recv() => match cmd {
                    None | Some(Input::Leave) => break "Opuszczono aktywność.",
                    Some(cmd) => Some(cmd),
                },
                _ = tokio::time::sleep(std::time::Duration::from_secs(2)) => None,
            };
            if matches!(cmd, Some(Input::End)) {
                // Validate the lease before ending even if this dialog was superseded.
                if let Err(e) = self.host.list(Some(&self.lease)).await {
                    break e;
                }
                match self
                    .host
                    .post("end", json!({"install":self.lease["install"]}))
                    .await
                {
                    Ok(_) => {
                        let _ = send(View::Closed(id, "Zakończono aktywność.")).await;
                        return;
                    }
                    Err(e) => break e,
                }
            }
            let mut warning = None;
            if let Some(command) = cmd {
                sequence += 1;
                if let Some(answers) = board.apply(command) {
                    let action = json!({
                        "op": "write", "sequence": sequence,
                        "expected": board.revision, "patch": {"answers": answers}
                    });
                    match self.act(action).await {
                        Ok(v) if v["conflict"] != true => {}
                        Ok(_) => warning = Some("Ktoś odpowiedział wcześniej."),
                        Err(e) => break e,
                    }
                } else {
                    warning = Some("Pytanie już się zmieniło.")
                }
            }
            checks += 1;
            let mut host = board.host;
            if !self.personal && checks >= 4 {
                checks = 0;
                match self.host.list(Some(&self.lease)).await {
                    Ok(l) => host = l.live.is_some_and(|l| l.host == self.host.me),
                    Err(e) => break e,
                }
            }
            let result = self
                .act(json!({"op":"read"}))
                .await
                .and_then(|v| quiz.board(&v, host, board.best));
            let mut next = match result {
                Ok(b) => b,
                Err(e) => break e,
            };
            if next.finished() && next.revision != board.revision {
                match self.save(next.score).await {
                    Ok(best) => next.best = best,
                    Err(_) => warning = Some("Nie zapisano rekordu."),
                }
            }
            let changed = board != next;
            board = next;
            if changed || warning.is_some() {
                let mut shown = board.clone();
                shown.warning = warning;
                if send(View::Update(id.clone(), shown)).await.is_err() {
                    break ENDED;
                }
            }
        };
        let left = self.leave().await;
        let _ = send(View::Closed(
            id,
            if left.is_err() && reason == "Opuszczono aktywność." {
                "Nie potwierdzono wyjścia. Sesja wygaśnie."
            } else {
                reason
            },
        ))
        .await;
    }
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
