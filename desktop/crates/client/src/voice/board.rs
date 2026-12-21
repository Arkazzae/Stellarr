//! Shared library over authenticated HTTP. Only the dedicated voice connection
//! can request playback. Auditions use an isolated local stream outside calls.
use super::*;
use crate::http::{checked, read, valid_id};
use reqwest::multipart::{Form, Part};
use std::path::PathBuf;
mod decode;
pub use decode::Pcm;
pub(in crate::voice) use decode::stream as sound_stream;
mod live;
pub(super) use live::{Controls, Stage, now_ms};

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sound {
    pub id: String,
    pub name: String,
    pub glyph: String,
    pub url: String,
    pub duration_seconds: f64,
    pub trim_start_seconds: f64,
    pub trim_end_seconds: f64,
}
impl Sound {
    fn asset(&self) -> Option<&str> {
        self.url.strip_prefix("/assets/").filter(|id| valid_id(id))
    }
    fn valid(&self) -> bool {
        valid_id(&self.id)
            && self.asset().is_some()
            && self.name.len() <= 128
            && self.glyph.len() <= 64
            && self.trim_start_seconds >= 0.
            && self.trim_end_seconds > self.trim_start_seconds
            && self.trim_end_seconds <= self.duration_seconds + 0.01
            && self.trim_end_seconds - self.trim_start_seconds <= 15.01
    }
    async fn samples(self, api: &Api) -> ResultWire<Pcm> {
        let bytes = self.recording(api).await?;
        tokio::task::spawn_blocking(move || decode::decode(bytes)?.window(&self))
            .await
            .map_err(|_| INVALID)?
    }
    /// The whole uploaded recording, before its trim.
    async fn recording(&self, api: &Api) -> ResultWire<Vec<u8>> {
        if !self.valid() {
            return Err(INVALID);
        }
        let mut res = checked(
            api.session(
                api.client
                    .get(format!("{}{}", api.origin, self.url))
                    .timeout(Duration::from_secs(8)),
            ),
        )
        .await?;
        let mut bytes = Vec::new();
        while let Some(chunk) = res.chunk().await.map_err(|_| NETWORK)? {
            if bytes.len() + chunk.len() > decode::MAX_BYTES {
                return Err(INVALID);
            }
            bytes.extend_from_slice(&chunk)
        }
        Ok(bytes)
    }
}
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rules {
    pub everyone_can_play: bool,
    pub rate_limited: bool,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Board {
    pub sounds: Vec<Sound>,
    pub settings: Rules,
    pub can_manage: bool,
    pub can_play: bool,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Library {
    pub servers: Vec<Group>,
    pub selected_id: Option<String>,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Group {
    pub server_name: String,
    pub sounds: Vec<Sound>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    pub name: String,
    pub glyph: String,
    pub start_ms: u32,
    pub end_ms: u32,
}
/// A recording opened for trimming: a file about to be added, or a saved
/// sound's upload by its ID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    File(PathBuf),
    Sound(String),
}
/// A decoded recording, whole, with the bars its waveform draws.
#[derive(Debug, Clone)]
pub struct Waveform {
    pub duration: f64,
    pub peaks: Vec<f32>,
    pub pcm: Pcm,
}
/// The bars a clip's waveform is drawn with, as on the web.
pub const BARS: usize = 96;
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    Load,
    Arrivals,
    Choose(String),
    Rules(bool, bool),
    Order(Vec<String>),
    Remove(String),
    Create(PathBuf, Edit),
    Change(String, Edit),
    Preview(String, bool),
    Bindings(keys::Bindings),
    Volume(u8),
    Audible(bool),
}
#[derive(Debug)]
pub enum View {
    Board(Board),
    Library(Library),
    Preview(Pcm),
    Keys(keys::Bindings),
    Volume(u8),
    Audible(bool),
}
#[derive(Debug)]
pub struct Account {
    /// The account's own id, so the call's sounds know your arrival from others'.
    pub me: String,
    pub keys: keys::Bindings,
    pub volume: u8,
    pub arrivals: bool,
}
impl Account {
    /// The account's id and its settings for the voice, with the defaults
    /// for what could not be read, and whether all of it was.
    pub(super) async fn load(api: &Api) -> (Self, bool) {
        let (me, settings) = tokio::join!(get(api, "/api/me"), get(api, "/api/me/settings"));
        let whole = me.is_ok() && settings.is_ok();
        let settings = settings.unwrap_or_default();
        let me = me.unwrap_or_default();
        let account = Self {
            me: me["id"]
                .as_str()
                .filter(|id| valid_id(id))
                .unwrap_or_default()
                .into(),
            keys: keys::Bindings::parse(&settings["keybinds"]),
            volume: settings["voice"]["soundboardVolume"]
                .as_u64()
                .unwrap_or(100)
                .min(100) as u8,
            arrivals: me["preferences"]["joinLeaveSound"]
                .as_bool()
                .unwrap_or(false),
        };
        (account, whole)
    }
}
async fn get(api: &Api, path: &str) -> ResultWire<Value> {
    read(api.session(api.client.get(format!("{}{path}", api.origin)))).await
}
pub(crate) async fn load(api: &Api) -> ResultWire<Board> {
    let board: Board =
        read(api.session(api.client.get(format!("{}/api/soundboard", api.origin)))).await?;
    if board.sounds.len() > 1024 || board.sounds.iter().any(|s| !s.valid()) {
        return Err(INVALID);
    }
    Ok(board)
}
async fn library(api: &Api) -> ResultWire<Library> {
    let library: Library =
        read(api.session(api.client.get(format!("{}/api/me/join-sound", api.origin)))).await?;
    if library
        .servers
        .iter()
        .flat_map(|g| &g.sounds)
        .any(|s| !s.valid() || s.trim_end_seconds - s.trim_start_seconds > 5.01)
    {
        return Err(INVALID);
    }
    Ok(library)
}
/// The audio file kinds a sound can be added from, as the web's picker.
pub const EXTENSIONS: [&str; 7] = ["wav", "mp3", "ogg", "opus", "webm", "m4a", "aac"];
/// A local audio file, read whole within the upload limit, with the name
/// and type it is sent under.
fn read_file(path: &std::path::Path) -> ResultWire<(Vec<u8>, &'static str, &'static str)> {
    use std::io::Read;
    let max = decode::MAX_BYTES as u64;
    let metadata = path.symlink_metadata().map_err(|_| INVALID)?;
    if !metadata.is_file() || metadata.len() > max {
        return Err(INVALID);
    }
    let (name, mime) = match path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "wav" => ("clip.wav", "audio/wav"),
        "mp3" => ("clip.mp3", "audio/mpeg"),
        "ogg" | "opus" => ("clip.ogg", "audio/ogg"),
        "webm" => ("clip.webm", "audio/webm"),
        "m4a" => ("clip.m4a", "audio/mp4"),
        "aac" => ("clip.aac", "audio/aac"),
        _ => return Err(INVALID),
    };
    let mut bytes = vec![];
    std::fs::File::open(path)
        .map_err(|_| INVALID)?
        .take(max + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| INVALID)?;
    Ok((bytes, name, mime))
}
/// Decodes a recording for the sound editor.
pub(crate) async fn waveform(api: &Api, source: Source) -> ResultWire<Waveform> {
    let bytes = match source {
        Source::File(path) => {
            tokio::task::spawn_blocking(move || read_file(&path))
                .await
                .map_err(|_| INVALID)??
                .0
        }
        Source::Sound(id) => {
            let board = load(api).await?;
            let sound = board.sounds.iter().find(|s| s.id == id).ok_or(INVALID)?;
            sound.recording(api).await?
        }
    };
    tokio::task::spawn_blocking(move || {
        let pcm = decode::decode(bytes)?;
        Ok(Waveform {
            duration: pcm.seconds(),
            peaks: pcm.peaks(BARS),
            pcm,
        })
    })
    .await
    .map_err(|_| INVALID)?
}
async fn upload(api: &Api, path: PathBuf, end_ms: u32) -> ResultWire<String> {
    let (part, duration) = tokio::task::spawn_blocking(move || {
        let (bytes, name, mime) = read_file(&path)?;
        let duration = decode::decode(bytes.clone())?.seconds();
        if end_ms as f64 > duration * 1000. + 0.5 {
            return Err("Koniec wykracza poza czas nagrania.");
        }
        Ok((
            Part::bytes(bytes)
                .file_name(name)
                .mime_str(mime)
                .map_err(|_| INVALID)?,
            duration,
        ))
    })
    .await
    .map_err(|_| INVALID)??;
    let form = Form::new()
        .part("file", part)
        .text("durationSeconds", duration.to_string());
    let value: Value = read(
        api.session(
            api.client
                .post(format!("{}/api/uploads/images", api.origin))
                .multipart(form),
        ),
    )
    .await?;
    Ok(value["id"]
        .as_str()
        .filter(|s| valid_id(s))
        .ok_or(INVALID)?
        .to_string())
}

pub(crate) async fn execute(api: &Api, req: Request) -> ResultWire<View> {
    use Request::*;
    let admin = format!("{}/api/admin/soundboard", api.origin);
    let settings = format!("{}/api/me/settings", api.origin);
    let prefs = format!("{}/api/me/preferences", api.origin);
    let send = |request| checked(api.session(request));
    match req {
        Load => return load(api).await.map(View::Board),
        Arrivals => return library(api).await.map(View::Library),
        Choose(id) if id.is_empty() || valid_id(&id) => {
            send(api.client.patch(prefs).json(&json!({"joinSoundId":id}))).await?;
            return library(api).await.map(View::Library);
        }
        Audible(on) => {
            send(api.client.patch(prefs).json(&json!({"joinLeaveSound":on}))).await?;
            return Ok(View::Audible(on));
        }
        Bindings(keys) => {
            send(
                api.client
                    .put(format!("{settings}/keybinds"))
                    .json(&keys.wire()?),
            )
            .await?;
            return Ok(View::Keys(keys));
        }
        Volume(level) if level <= 100 => {
            let mut voice = get(api, "/api/me/settings").await?["voice"].take();
            if voice.is_null() {
                voice = json!({})
            }
            if !voice.is_object() {
                return Err(INVALID);
            }
            voice["soundboardVolume"] = json!(level);
            send(api.client.put(format!("{settings}/voice")).json(&voice)).await?;
            return Ok(View::Volume(level));
        }
        Preview(id, arrival) => {
            let sound = if arrival {
                library(api)
                    .await?
                    .servers
                    .into_iter()
                    .flat_map(|g| g.sounds)
                    .find(|s| s.id == id)
            } else {
                load(api).await?.sounds.into_iter().find(|s| s.id == id)
            }
            .ok_or(INVALID)?;
            return sound.samples(api).await.map(View::Preview);
        }
        task => {
            let board = load(api).await?;
            if !board.can_manage {
                return Err(crate::ACCESS);
            }
            let has = |id: &str| board.sounds.iter().any(|s| s.id == id);
            let request = match &task {
                Rules(everyone, limit) => api
                    .client
                    .patch(format!("{admin}/settings"))
                    .json(&json!({"everyoneCanPlay":everyone,"rateLimited":limit})),
                Order(ids)
                    if ids.len() == board.sounds.len()
                        && ids
                            .iter()
                            .enumerate()
                            .all(|(i, id)| has(id) && !ids[..i].contains(id)) =>
                {
                    api.client
                        .put(format!("{admin}/order"))
                        .json(&json!({"soundIds":ids}))
                }
                Remove(id) if has(id) => api.client.delete(format!("{admin}/sounds/{id}")),
                Change(_, e) | Create(_, e) => {
                    if !(150..=15000).contains(&e.end_ms.saturating_sub(e.start_ms))
                        || !(1..=32).contains(&e.name.trim().encode_utf16().count())
                        || !(1..=16).contains(&e.glyph.trim().encode_utf16().count())
                    {
                        return Err(
                            "Nazwa do 32 znaków, symbol do 16. Fragment od 150 do 15 000 ms.",
                        );
                    }
                    let mut body = json!({"name":e.name.trim(),"glyph":e.glyph.trim(),"trimStartSeconds":e.start_ms as f64/1000.,"trimEndSeconds":e.end_ms as f64/1000.});
                    match &task {
                        Create(path, _) => {
                            body["attachmentId"] =
                                json!(upload(api, path.clone(), e.end_ms).await?);
                            api.client.post(format!("{admin}/sounds"))
                        }
                        Change(id, _) if has(id) => {
                            api.client.patch(format!("{admin}/sounds/{id}"))
                        }
                        _ => return Err(INVALID),
                    }
                    .json(&body)
                }
                _ => return Err(INVALID),
            };
            send(request).await?;
        }
    }
    load(api).await.map(View::Board)
}
