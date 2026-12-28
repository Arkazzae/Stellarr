//! The voice settings, kept as the web keeps them (its lib/voice/settings.ts
//! and ClientSettingsSync.tsx): every change at once on this computer, in a
//! file of the signed-in account, and a moment later on the account itself.
//! The devices, the sensitivity, push to talk and which keys work outside
//! the app's windows stay with the computer;
//! the sensitivity has a preference of its own on the account. Capture
//! permissions, checks, active devices, window titles, call IDs and keys
//! are never kept.
use super::{outbox::Outbox, *};
use crate::http::checked;
use serde::Serialize;
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
};

/// The version of the web's stored object; one of another is left alone.
const VERSION: u64 = 1;
/// A slider moved for a while is written once.
const WRITE: Duration = Duration::from_millis(250);
/// The web's SAVE_DELAY_MS: once the changes rest this long, they are sent.
const SEND: Duration = Duration::from_millis(500);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Settings {
    pub tuning: audio::Tuning,
    pub push_to_talk: bool,
    pub camera_quality: u8,
    pub screen_quality: u8,
    pub soundboard_volume: u8,
    pub devices: [Option<String>; 3],
    /// What those are shown as, where that is not their name.
    #[serde(default)]
    pub labels: [Option<String>; 3],
    /// Which keys work outside the app's windows.
    #[serde(default)]
    pub outside: outside::Choice,
    /// Whether a shared screen or window takes along what other programs
    /// play. It stays with the computer.
    #[serde(default)]
    pub share_audio: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            tuning: Default::default(),
            push_to_talk: false,
            camera_quality: 0,
            screen_quality: 0,
            soundboard_volume: 100,
            devices: Default::default(),
            labels: Default::default(),
            outside: Default::default(),
            share_audio: false,
        }
    }
}
const CAMERA: [&str; 3] = ["balanced", "economy", "sharp"];
const SCREEN: [&str; 4] = ["balanced", "economy", "sharp", "ultra"];
const OPUS: [&str; 6] = [
    "auto", "economy", "balanced", "clarity", "premium", "studio",
];
const PROFILES: [&str; 5] = ["off", "natural", "studio", "broadcast", "custom"];
const EQ: [&str; 4] = ["warmthDb", "mudDb", "presenceDb", "airDb"];
/// A name's place in a list, the default's for one it does not hold.
fn place(names: &[&str], value: &Value, default: u8) -> u8 {
    value
        .as_str()
        .and_then(|v| names.iter().position(|n| *n == v))
        .map_or(default, |i| i as u8)
}
/// A number on a slider of `step`, kept within its ends.
fn snapped(value: &Value, min: f64, max: f64, step: f64, default: f64) -> f64 {
    let v = value.as_f64().unwrap_or(default);
    (v.clamp(min, max) / step).round()
}
impl Settings {
    fn valid(&self) -> bool {
        self.tuning.valid()
            && self.soundboard_volume <= 100
            && usize::from(self.camera_quality) < CAMERA.len()
            && usize::from(self.screen_quality) < SCREEN.len()
            && self
                .devices
                .iter()
                .chain(&self.labels)
                .flatten()
                .all(|n| !n.is_empty() && n.len() < 512 && !n.chars().any(char::is_control))
    }
    /// The account's voice section, as the web writes it.
    fn wire(&self) -> Value {
        let t = &self.tuning;
        let mut tuning = json!({ "compression": t.compression });
        for (name, half) in EQ.iter().zip(t.eq) {
            tuning[*name] = json!(f64::from(half) / 2.);
        }
        json!({
            "version": VERSION,
            "outputVolume": t.output_volume,
            "soundboardVolume": self.soundboard_volume,
            "playbackProfile": PROFILES[usize::from(t.profile)],
            "playbackTuning": tuning,
            "cameraQuality": CAMERA[usize::from(self.camera_quality)],
            "opusProfile": OPUS[usize::from(t.opus)],
            "screenShareQuality": SCREEN[usize::from(self.screen_quality)],
            "noiseSuppression": t.noise,
            "echoCancellation": t.echo_cancellation,
            "autoGainControl": t.auto_gain_control,
            "inputGainDb": t.input_gain_db,
            "inputGate": t.input_gate,
        })
    }
    /// Lays the account's section over these. A value that cannot be read
    /// costs its own default, as the web's parser has it. False for a
    /// section of another version, which is left alone.
    fn take(&mut self, wire: &Value) -> bool {
        if wire["version"] != VERSION {
            return false;
        }
        let default = Self::default();
        let percent = |v: &Value, d: u8| snapped(v, 0., 100., 1., f64::from(d)) as u8;
        let switch = |v: &Value| v.as_bool().unwrap_or(true);
        let t = &mut self.tuning;
        t.output_volume = percent(&wire["outputVolume"], 100);
        self.soundboard_volume = percent(&wire["soundboardVolume"], 100);
        let profile = place(&PROFILES, &wire["playbackProfile"], default.tuning.profile);
        t.preset(profile);
        if profile == 4 {
            let own = &wire["playbackTuning"];
            for (i, name) in EQ.iter().enumerate() {
                let d = f64::from(default.tuning.eq[i]) / 2.;
                t.eq[i] = snapped(&own[*name], -12., 12., 0.5, d) as i8;
            }
            t.compression = percent(&own["compression"], default.tuning.compression);
        }
        t.opus = place(&OPUS, &wire["opusProfile"], 0);
        t.noise = serde_json::from_value(wire["noiseSuppression"].clone()).unwrap_or_default();
        t.echo_cancellation = switch(&wire["echoCancellation"]);
        t.auto_gain_control = switch(&wire["autoGainControl"]);
        t.input_gate = switch(&wire["inputGate"]);
        t.input_gain_db = snapped(&wire["inputGainDb"], -12., 24., 1., 0.) as i8;
        self.camera_quality = place(&CAMERA, &wire["cameraQuality"], 0);
        self.screen_quality = place(&SCREEN, &wire["screenShareQuality"], 0);
        true
    }
}

#[derive(Serialize, Deserialize)]
struct File {
    version: u64,
    /// Changed here and not confirmed by the account yet: at the next
    /// sign-in this computer's values are the newer ones.
    pending: bool,
    #[serde(flatten)]
    settings: Settings,
}
/// Where the voice keeps its files.
pub(super) fn location() -> Option<PathBuf> {
    Some(crate::system::config_dir()?.join("voice-v1.json"))
}
fn load(path: &Path) -> Option<(Settings, bool)> {
    if !path.is_file() || path.is_symlink() {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(8193)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() > 8192 {
        return None;
    }
    let data: File = serde_json::from_slice(&bytes).ok()?;
    (data.version == VERSION && data.settings.valid()).then_some((data.settings, data.pending))
}
/// Writes `bytes` readable by this user only, whole or not at all.
pub(crate) fn replace(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    fs::create_dir_all(path.parent().unwrap())?;
    let tmp = path.with_extension(uuid::Uuid::new_v4().to_string());
    let mut options = fs::OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut f = options.create_new(true).write(true).open(&tmp)?;
    let result = f.write_all(bytes).and_then(|_| f.sync_all());
    drop(f);
    let result = result.and_then(|_| fs::rename(&tmp, path));
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

/// Keeps one account's settings: the controller notes every change here,
/// and the voice's thread writes and sends them.
#[derive(Debug, Default)]
pub(crate) struct Keeper {
    /// The account's file; none for a detached controller.
    path: Option<PathBuf>,
    held: Mutex<Held>,
    /// Held while the file is written, so an older write never lands last.
    writing: Mutex<()>,
    /// Counts the changes, for those who wait for one.
    changes: watch::Sender<u64>,
}
#[derive(Debug, Default)]
struct Held {
    now: Settings,
    /// The file has the settings; without one the soundboard waits for the
    /// account's level.
    kept: bool,
    unwritten: bool,
    /// Changed here and not confirmed by the account.
    pending: bool,
    /// The account's own values have been read: from here on changes go up.
    read: bool,
    /// What the account holds, when that is known.
    account: Option<Value>,
    /// The account did not take the last ones: they wait for another change.
    refused: bool,
    changed: Option<Instant>,
    /// The sensitivity the account holds, and the one let go of and not
    /// taken by it yet.
    sensitivity: u8,
    released: Option<u8>,
}
/// The keeper last used, which the next controller of the same account
/// carries on with: after a change of server the file may not have the last
/// moment's changes yet.
static LAST: Mutex<Option<Arc<Keeper>>> = Mutex::new(None);

impl Keeper {
    /// The keeper of `owner`'s settings, in a file beside `base`.
    pub fn of(base: Option<&Path>, owner: &str) -> Arc<Self> {
        let path = base.and_then(|base| {
            let name = people::file_name(owner)?;
            Some(base.parent()?.join("voice").join(name))
        });
        let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(keeper) = last.as_ref().filter(|k| k.path == path) {
            return keeper.clone();
        }
        let keeper = Arc::new(Self::open(path));
        *last = Some(keeper.clone());
        keeper
    }
    pub fn open(path: Option<PathBuf>) -> Self {
        let kept = path.as_deref().and_then(load);
        let held = Held {
            kept: kept.is_some(),
            pending: kept.as_ref().is_some_and(|(_, pending)| *pending),
            now: kept.map(|(settings, _)| settings).unwrap_or_default(),
            ..Default::default()
        };
        Self {
            path,
            held: Mutex::new(held),
            ..Default::default()
        }
    }
    fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// The settings, and whether this computer has any of its own.
    pub(super) fn settings(&self) -> (Settings, bool) {
        let held = self.held();
        (held.now.clone(), held.kept)
    }
    fn tell(&self) {
        self.changes.send_modify(|n| *n = n.wrapping_add(1));
    }
    /// The controller's settings as they are now.
    fn note(&self, now: Settings) {
        let mut held = self.held();
        if held.now == now {
            return;
        }
        if held.read && Some(now.wire()) != held.account {
            (held.pending, held.refused) = (true, false);
            held.changed = Some(Instant::now());
        }
        held.now = now;
        (held.unwritten, held.kept) = (true, true);
        drop(held);
        self.tell();
    }
    /// The person let go of the sensitivity, which the account keeps apart.
    fn release(&self, level: u8) {
        self.held().released = Some(level);
        self.tell();
    }
    /// The account's values, read at a sign-in: what this computer goes on
    /// with. An account without a section takes this computer's, unless they
    /// are only the defaults, which would let a computer signed in once
    /// overwrite what was set up on another. Changes the account never
    /// confirmed are newer than what it holds.
    pub(super) fn arrived(&self, account: &board::Account) -> Settings {
        let mut held = self.held();
        if let Some(level) = account.sensitivity {
            held.sensitivity = level;
            if held.released.is_none() {
                held.now.tuning.vad_sensitivity = level;
            }
        }
        if let Some(section) = &account.voice {
            held.read = true;
            if section.is_null() || held.pending {
                held.account = None;
                if held.pending || held.now.wire() != Settings::default().wire() {
                    (held.pending, held.refused) = (true, false);
                }
            } else {
                held.account = held.now.take(section).then(|| held.now.wire());
            }
        }
        held.unwritten = true;
        let now = held.now.clone();
        drop(held);
        self.tell();
        now
    }
    /// Writes what the file does not have yet. A disk that refuses costs the
    /// settings their next start, as a browser without storage does.
    pub fn write(&self) {
        let _turn = self.writing.lock();
        let (path, file) = {
            let mut held = self.held();
            let (true, Some(path)) = (held.unwritten, &self.path) else {
                return;
            };
            held.unwritten = false;
            let file = File {
                version: VERSION,
                pending: held.pending,
                settings: held.now.clone(),
            };
            (path, file)
        };
        let _ = serde_json::to_vec(&file).map(|bytes| replace(path, &bytes));
    }
    /// What the account has not been sent, and when it may go.
    fn unsent(&self) -> Option<Instant> {
        let held = self.held();
        (held.read && held.pending && !held.refused)
            .then(|| held.changed.map_or_else(Instant::now, |at| at + SEND))
    }
    /// Keeps the file and the account up with the settings, for as long as
    /// it is polled. The disk and the server never hold each other up.
    pub(super) async fn follow(self: Arc<Self>, api: &Api, mail: &Outbox) {
        tokio::join!(
            self.follow_file(),
            self.follow_section(api),
            self.follow_sensitivity(api, mail)
        );
    }
    async fn follow_file(self: &Arc<Self>) {
        let mut changes = self.changes.subscribe();
        loop {
            changes.borrow_and_update();
            if self.held().unwritten && self.path.is_some() {
                tokio::time::sleep(WRITE).await;
                let keeper = self.clone();
                // Off the thread the calls run on: a disk can take its time.
                let _ = tokio::task::spawn_blocking(move || keeper.write()).await;
            } else if changes.changed().await.is_err() {
                return;
            }
        }
    }
    async fn follow_section(&self, api: &Api) {
        let mut changes = self.changes.subscribe();
        loop {
            changes.borrow_and_update();
            let Some(at) = self.unsent() else {
                if changes.changed().await.is_err() {
                    return;
                }
                continue;
            };
            tokio::select! {
                biased;
                _ = changes.changed() => continue,
                _ = tokio::time::sleep_until(at.into()) => {}
            }
            let wire = self.held().now.wire();
            let known = self.held().account.as_ref() == Some(&wire);
            let taken = known
                || checked(
                    api.session(
                        api.client
                            .put(format!("{}/api/me/settings/voice", api.origin))
                            .timeout(Duration::from_secs(20))
                            .json(&wire),
                    ),
                )
                .await
                .is_ok();
            let mut held = self.held();
            let same = held.now.wire() == wire;
            held.account = taken.then_some(wire);
            if taken && same {
                (held.pending, held.unwritten) = (false, true);
            } else if !taken && same {
                held.refused = true;
            }
            drop(held);
            self.tell();
        }
    }
    async fn follow_sensitivity(&self, api: &Api, mail: &Outbox) {
        let mut changes = self.changes.subscribe();
        loop {
            changes.borrow_and_update();
            let Some(level) = self.held().released else {
                if changes.changed().await.is_err() {
                    return;
                }
                continue;
            };
            let taken = checked(
                api.session(
                    api.client
                        .patch(format!("{}/api/me/preferences", api.origin))
                        .timeout(Duration::from_secs(20))
                        .json(&json!({ "vadSensitivity": level })),
                ),
            )
            .await
            .is_ok();
            let back = {
                let mut held = self.held();
                if taken {
                    held.sensitivity = level;
                }
                // One let go of meanwhile goes next.
                (held.released == Some(level)).then(|| {
                    held.released = None;
                    (!taken).then_some(held.sensitivity)
                })
            };
            if let Some(Some(level)) = back {
                mail.emit(Event::Voice(Update::Sensitivity(level))).await;
            }
        }
    }
}
impl Controller {
    /// Starts from the settings `keeper` holds, and keeps them there.
    pub(super) fn kept_by(&mut self, keeper: Arc<Keeper>) {
        let (settings, kept) = keeper.settings();
        self.keeper = keeper;
        self.adopt(settings);
        // Never start at full volume while the account's own is on its way.
        if !kept {
            self.board.volume = 0;
        }
    }
    /// Takes `settings` whole, devices and all.
    pub(super) fn adopt(&mut self, settings: Settings) {
        let r = &mut self.routes;
        r.tuning = settings.tuning;
        r.ptt = settings.push_to_talk;
        r.selected = settings.devices;
        self.labels = settings.labels;
        (r.quality, r.screen_quality) = (settings.camera_quality, settings.screen_quality);
        self.board_level = settings.soundboard_volume;
        self.board.volume = settings.soundboard_volume;
        self.outside.choice = settings.outside;
        self.share_audio = settings.share_audio;
    }
    /// Notes the settings as they are now, on every way out to the call.
    pub(super) fn note_settings(&self) {
        let r = &self.routes;
        self.keeper.note(Settings {
            tuning: r.tuning,
            push_to_talk: r.ptt,
            camera_quality: r.quality,
            screen_quality: r.screen_quality,
            soundboard_volume: self.board_level,
            devices: r.selected.clone(),
            labels: self.labels.clone(),
            outside: self.outside.choice.clone(),
            share_audio: self.share_audio,
        });
    }
    /// Writes a change still waiting to be written, as when the settings
    /// close.
    pub fn write_settings(&self) {
        self.keeper.write();
    }
    /// The sensitivity stands: the account keeps it, as the web sends it
    /// once its slider is let go of.
    pub fn release_sensitivity(&self) {
        self.keeper.release(self.routes.tuning.vad_sensitivity);
    }
    /// Everything back as it starts, the devices and the input mode too, as
    /// the web's reset has it.
    pub fn reset_voice_settings(&mut self) {
        self.set_push_to_talk(false);
        for kind in [
            DeviceKind::Microphone,
            DeviceKind::Speaker,
            DeviceKind::Camera,
        ] {
            self.choose_device(kind, None);
        }
        self.adopt(Settings::default());
        self.send();
        self.release_sensitivity();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file() -> PathBuf {
        std::env::temp_dir().join(format!("stellarr-voice-{}.json", uuid::Uuid::new_v4()))
    }
    fn account(voice: Option<Value>, sensitivity: Option<u8>) -> board::Account {
        board::Account {
            me: "me".into(),
            keys: Default::default(),
            arrivals: false,
            voice,
            sensitivity,
        }
    }
    /// Settings no account or computer starts with.
    fn own() -> Settings {
        let mut s = Settings::default();
        s.tuning.preset(3);
        s.tuning.profile = 4;
        s.tuning.eq = [-1, 0, 3, 24];
        s.tuning.input_gain_db = -3;
        s.tuning.noise = audio::Noise::Speex;
        s.tuning.opus = 4;
        s.tuning.input_gate = false;
        s.tuning.vad_sensitivity = 20;
        (s.camera_quality, s.screen_quality, s.soundboard_volume) = (2, 3, 35);
        s.push_to_talk = true;
        s.devices = [Some("USB".into()), None, None];
        (s.outside.talk, s.outside.mutes) = (Some(false), true);
        s.share_audio = true;
        s
    }

    #[test]
    fn the_accounts_section_reads_and_writes_as_the_webs() {
        let mine = own();
        let wire = mine.wire();
        assert_eq!(
            wire,
            json!({
                "version": 1, "outputVolume": 100, "soundboardVolume": 35,
                "playbackProfile": "custom",
                "playbackTuning": {
                    "warmthDb": -0.5, "mudDb": 0.0, "presenceDb": 1.5, "airDb": 12.0,
                    "compression": 90,
                },
                "cameraQuality": "sharp", "opusProfile": "premium",
                "screenShareQuality": "ultra", "noiseSuppression": "speex",
                "echoCancellation": true, "autoGainControl": true,
                "inputGainDb": -3, "inputGate": false,
            })
        );
        // Another computer takes all of it but what belongs to a computer.
        let mut other = Settings::default();
        assert!(other.take(&wire));
        assert_eq!(other.wire(), wire);
        assert_eq!(
            (other.push_to_talk, other.tuning.vad_sensitivity),
            (false, 60)
        );
        assert_eq!(other.devices, [None, None, None]);
        assert_eq!(other.outside, Default::default());
        // A value nobody can read costs its own default, no other.
        let mut torn = wire.clone();
        torn["noiseSuppression"] = json!("krisp");
        torn["inputGainDb"] = json!(400);
        torn["playbackTuning"]["mudDb"] = json!("much");
        assert!(other.take(&torn));
        assert_eq!(other.tuning.noise, audio::Noise::Browser);
        assert_eq!((other.tuning.input_gain_db, other.tuning.eq[1]), (24, -9));
        assert_eq!(other.tuning.opus, 4);
        assert!(!own().take(&json!({ "version": 2 })));
    }
    #[test]
    fn a_change_never_confirmed_wins_over_the_accounts_at_the_next_start() {
        let path = file();
        let keeper = Keeper::open(Some(path.clone()));
        assert!(!keeper.settings().1);
        // Before the account has been read nothing counts as newer than it.
        keeper.note(own());
        let theirs = json!({ "version": 1, "inputGainDb": 7 });
        let taken = keeper.arrived(&account(Some(theirs.clone()), Some(45)));
        assert_eq!(taken.tuning.input_gain_db, 7);
        assert_eq!(taken.tuning.vad_sensitivity, 45);
        // What belongs to the computer stays.
        assert!(taken.push_to_talk && taken.devices[0].is_some());
        assert_eq!(taken.outside, own().outside);
        assert!(keeper.unsent().is_none());
        // Changed after that and never sent, it is there at the next start,
        // and the account's older value does not come back over it.
        keeper.note(own());
        assert!(keeper.unsent().is_some());
        keeper.write();
        let next = Keeper::open(Some(path.clone()));
        assert_eq!(next.settings(), (own(), true));
        let taken = next.arrived(&account(Some(theirs), None));
        assert_eq!(taken.wire(), own().wire());
        assert!(next.unsent().is_some());
        fs::remove_file(path).unwrap();
    }
    #[test]
    fn a_file_from_before_the_keys_outside_the_window_still_counts() {
        let path = file();
        let kept = File {
            version: VERSION,
            pending: false,
            settings: own(),
        };
        let mut old = serde_json::to_value(kept).unwrap();
        assert!(old.as_object_mut().unwrap().remove("outside").is_some());
        replace(&path, &serde_json::to_vec(&old).unwrap()).unwrap();
        let now = Settings {
            outside: Default::default(),
            ..own()
        };
        assert_eq!(load(&path), Some((now, false)));
        fs::remove_file(path).unwrap();
    }
    #[test]
    fn an_account_without_settings_takes_this_computers_but_not_bare_defaults() {
        let keeper = Keeper::open(None);
        keeper.arrived(&account(Some(Value::Null), Some(60)));
        assert!(keeper.unsent().is_none());
        let keeper = Keeper::open(None);
        keeper.note(own());
        keeper.arrived(&account(Some(Value::Null), Some(60)));
        assert!(keeper.unsent().is_some());
        // An account that could not be read is sent nothing.
        let keeper = Keeper::open(None);
        keeper.note(own());
        keeper.arrived(&account(None, None));
        assert!(keeper.unsent().is_none());
        keeper.note(Settings::default());
        assert!(keeper.unsent().is_none());
    }

    /// A server that takes, or refuses, what it is sent, and says what.
    async fn taking(status: &'static str) -> (Api, tokio::sync::mpsc::Receiver<(String, Value)>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let api = Api {
            origin: format!("http://{}", socket.local_addr().unwrap()),
            cookie: "mock=only".parse().unwrap(),
            server: "srv".into(),
            client: Default::default(),
        };
        let (tell, told) = tokio::sync::mpsc::channel(8);
        tokio::spawn(async move {
            while let Ok((mut tcp, _)) = socket.accept().await {
                let (mut bytes, mut chunk) = (Vec::new(), [0; 4096]);
                let body = loop {
                    let n = tcp.read(&mut chunk).await.unwrap();
                    assert!(n > 0);
                    bytes.extend_from_slice(&chunk[..n]);
                    let text = String::from_utf8_lossy(&bytes);
                    if let Some((_, body)) = text.split_once("\r\n\r\n")
                        && let Ok(body) = serde_json::from_str::<Value>(body)
                    {
                        break body;
                    }
                };
                let text = String::from_utf8_lossy(&bytes);
                let line = text.lines().next().unwrap().to_owned();
                let reply = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
                );
                tcp.write_all(reply.as_bytes()).await.unwrap();
                if tell.send((line, body)).await.is_err() {
                    return;
                }
            }
        });
        (api, told)
    }
    /// Runs the keeper's follower beside `then`.
    async fn beside<T>(
        keeper: &Arc<Keeper>,
        api: &Api,
        mail: &Outbox,
        then: impl Future<Output = T>,
    ) -> T {
        tokio::select! {
            _ = keeper.clone().follow(api, mail) => unreachable!(),
            done = then => done,
        }
    }
    #[tokio::test]
    async fn a_dragged_slider_reaches_the_file_and_the_account_once() {
        let (api, mut told) = taking("200 OK").await;
        let path = file();
        let keeper = Arc::new(Keeper::open(Some(path.clone())));
        keeper.arrived(&account(Some(json!({ "version": 1 })), Some(60)));
        let mail = Outbox::default();
        beside(&keeper, &api, &mail, async {
            let mut s = Settings::default();
            for volume in (40..100).rev().step_by(5) {
                s.tuning.output_volume = volume;
                keeper.note(s.clone());
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            let (line, body) = told.recv().await.unwrap();
            assert!(line.starts_with("PUT /api/me/settings/voice "), "{line}");
            assert_eq!(body, s.wire());
            tokio::time::sleep(Duration::from_millis(900)).await;
            assert!(told.try_recv().is_err());
            assert_eq!(load(&path), Some((s, false)));
        })
        .await;
        fs::remove_file(path).unwrap();
    }
    #[tokio::test]
    async fn a_refused_change_waits_and_a_refused_sensitivity_goes_back() {
        let (api, mut told) = taking("503 Service Unavailable").await;
        let keeper = Arc::new(Keeper::open(None));
        keeper.arrived(&account(Some(json!({ "version": 1 })), Some(45)));
        let mail = Outbox::default();
        beside(&keeper, &api, &mail, async {
            keeper.note(own());
            told.recv().await.unwrap();
            tokio::time::sleep(Duration::from_millis(700)).await;
            assert!(told.try_recv().is_err());
            assert!(keeper.held().pending);
            keeper.release(80);
            let (line, body) = told.recv().await.unwrap();
            assert!(line.starts_with("PATCH /api/me/preferences "), "{line}");
            assert_eq!(body, json!({ "vadSensitivity": 80 }));
            tokio::time::sleep(Duration::from_millis(50)).await;
        })
        .await;
        let queued = mail.queued();
        assert!(matches!(
            &queued[..],
            [Event::Voice(Update::Sensitivity(45))]
        ));
    }
}
