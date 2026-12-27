//! Reconcile out-of-order SFU directories, participant snapshots and voice
//! state. Audio sharing a video stream is ambiguous until its owner names it.
use super::*;
use std::collections::{BTreeMap, HashSet};

#[derive(Default)]
pub(super) struct Directory {
    seq: Option<i64>,
    pub activity: Option<Activity>,
    pub roster: Option<Roster>,
    peer_id: String,
    pub local_id: Option<String>,
    encrypted: bool,
    pub joined: bool,
    seated: HashMap<String, Seat>,
    roles: HashMap<String, State>,
}
struct Seat {
    muted: bool,
    bot: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct State {
    camera_stream_id: Option<String>,
    screen_stream_id: Option<String>,
    #[serde(default)]
    encrypted: Option<bool>,
    #[serde(default, deserialize_with = "watching")]
    watching: Option<Watching>,
}
/// The screen somebody watches, by its owner and its stream.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Watching {
    user_id: String,
    stream_id: String,
}
/// A malformed one is dropped and the rest of the state stays: it only says
/// who watches whom, never what plays.
fn watching<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Option<Watching>, D::Error> {
    Ok(serde_json::from_value(Value::deserialize(from)?).unwrap_or_default())
}
impl Directory {
    pub fn new(peer_id: String, encrypted: bool) -> Self {
        Self {
            peer_id,
            encrypted,
            ..Default::default()
        }
    }
    /// The connection that told all this is lost. Whom it named stays until
    /// the next one lists the seats, from a server that may count its lists
    /// from the start.
    pub fn unseat(&mut self) {
        (self.seq, self.roster) = (None, None)
    }
    /// The person called has a seat.
    pub fn peer_here(&self) -> bool {
        self.seated.contains_key(&self.peer_id)
    }
    pub fn paired(&self) -> bool {
        self.seated.len() == 2
            && self.peer_here()
            && self
                .local_id
                .as_ref()
                .is_none_or(|id| self.seated.contains_key(id))
    }
    /// Someone other than the person called says how they take part.
    pub fn mismatch(&self) -> bool {
        self.roles.keys().any(|id| id != &self.peer_id)
    }
    /// The person called says they encrypt.
    pub fn peer_encrypts(&self) -> bool {
        (self.roles.get(&self.peer_id)).is_some_and(|r| r.encrypted == Some(true))
    }
    /// This side encrypts from now on.
    pub fn encrypt(&mut self) {
        self.encrypted = true;
    }
    // The hub never reflects our own state. Wait for the peer to explicitly
    // agree on the encryption mode before accepting or sending private media.
    pub fn ready(&self) -> bool {
        self.paired()
            && self
                .roles
                .iter()
                .any(|(id, r)| id == &self.peer_id && r.encrypted == Some(self.encrypted))
    }
    pub fn receive(&mut self, frame: &Value) -> ResultWire<()> {
        let data = &frame["data"];
        match frame["name"].as_str() {
            Some("VoiceActivityChanged") => {
                self.activity = serde_json::from_value::<Activity>(data["activity"].clone())
                    .ok()
                    .filter(|a| {
                        !a.name.is_empty()
                            && a.name.len() <= 256
                            && a.install.len() <= 256
                            && a.participants.len() <= 4096
                    });
            }
            Some("VoiceParticipantChanged") => {
                let roster: Roster = serde_json::from_value(data.clone()).map_err(|_| INVALID)?;
                if self.seq.is_none_or(|n| n < roster.sequence) {
                    self.seq = Some(roster.sequence);
                    self.roster = Some(roster.clone());
                    self.joined |= roster
                        .participants
                        .iter()
                        .any(|m| !self.seated.contains_key(&m.user_id));
                    self.seated = roster
                        .participants
                        .into_iter()
                        .map(|m| {
                            (
                                m.user_id,
                                Seat {
                                    muted: m.muted,
                                    bot: m.bot,
                                },
                            )
                        })
                        .collect();
                    self.roles.retain(|user, _| self.seated.contains_key(user));
                }
            }
            Some("VoiceSignal") if data["kind"] == "state" && data["protocolVersion"] == 1 => {
                if let Some(user) = data["fromUserId"].as_str() {
                    if let Some(state) = data["payload"]
                        .as_str()
                        .and_then(|s| serde_json::from_str(s).ok())
                    {
                        if self.roles.len() < 4096 || self.roles.contains_key(user) {
                            self.roles.insert(user.to_owned(), state);
                        }
                    } else {
                        self.roles.remove(user);
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
    pub fn video(&self, tracks: &[Value]) -> Vec<Track> {
        if self.encrypted && !self.ready() {
            return vec![];
        }
        tracks
            .iter()
            .filter(|v| v["kind"] == "video")
            .filter_map(|v| {
                let user = v["userId"].as_str()?;
                let role = self.roles.get(user)?;
                let stream = v["streamId"].as_str()?;
                if !self.seated.contains_key(user)
                    || role.encrypted.unwrap_or(false) != self.encrypted
                    || stream.is_empty()
                {
                    return None;
                }
                let source = if role.screen_stream_id.as_deref() == Some(stream) {
                    Source::Screen
                } else if role.camera_stream_id.as_deref() == Some(stream) {
                    Source::Camera
                } else {
                    return None;
                };
                Some(Track {
                    mid: v["mid"].as_str()?.into(),
                    user: user.into(),
                    stream: stream.into(),
                    source,
                })
            })
            .collect()
    }
    /// What the media server says of the pictures in `sources`.
    pub fn streams(&self, tracks: &[Value], sources: &[Track]) -> Streams {
        let entry = |t: &Track, kind: &str| {
            tracks.iter().find(|v| {
                v["kind"] == kind
                    && v["userId"].as_str() == Some(t.user.as_str())
                    && v["streamId"].as_str() == Some(t.stream.as_str())
            })
        };
        Streams {
            held: sources
                .iter()
                .filter(|t| entry(t, "video").is_some_and(|v| v["heldBack"] == true))
                .cloned()
                .collect(),
            sounding: sources
                .iter()
                .filter(|t| t.source == Source::Screen && entry(t, "audio").is_some())
                .map(|t| t.user.clone())
                .collect(),
            sealed: BTreeMap::new(),
            watchers: BTreeMap::new(),
        }
    }
    /// Who watches whose screen, as each of them says; `own` is your id and
    /// your screen's stream while it is shared. One that names a stream its
    /// owner no longer shares watches nothing.
    pub fn watchers(&self, own: Option<(&str, &str)>) -> BTreeMap<String, Vec<String>> {
        let mut out = BTreeMap::<String, Vec<String>>::new();
        for (user, role) in &self.roles {
            let Some(w) = role.watching.as_ref().filter(|w| &w.user_id != user) else {
                continue;
            };
            let own = own.filter(|(user, _)| *user == w.user_id);
            let shared = own.map(|(_, stream)| stream).or_else(|| {
                (self.roles.get(&w.user_id)).and_then(|r| r.screen_stream_id.as_deref())
            });
            if self.seated.contains_key(user) && shared == Some(&w.stream_id) {
                out.entry(w.user_id.clone()).or_default().push(user.clone());
            }
        }
        for users in out.values_mut() {
            users.sort_unstable()
        }
        out
    }
    /// Whose sound or picture this side cannot open now: a section of theirs
    /// whose frames stopped opening, or everything of somebody who encrypts
    /// when this side does not, or the other way round
    /// (webrtcSfu.ts 307–333).
    pub fn sealed(
        &self,
        tracks: &[Value],
        failing: impl Fn(&str) -> bool,
    ) -> BTreeMap<String, Sealed> {
        let mut out = BTreeMap::<String, Sealed>::new();
        for t in tracks {
            let (Some(mid), Some(user)) = (t["mid"].as_str(), t["userId"].as_str()) else {
                continue;
            };
            if self.seated.contains_key(user) && failing(mid) {
                let entry = out.entry(user.to_owned()).or_default();
                if t["kind"] == "video" {
                    entry.video = true
                } else {
                    entry.audio = true
                }
            }
        }
        for (user, role) in &self.roles {
            if !self.seated.contains_key(user) || role.encrypted.unwrap_or(false) == self.encrypted
            {
                continue;
            }
            let entry = out.entry(user.clone()).or_default();
            entry.audio = true;
            entry.video |= role.camera_stream_id.is_some() || role.screen_stream_id.is_some();
        }
        out
    }
    /// Whether what `user` sends as `stream` is their voice and not the
    /// sound of a screen they share.
    pub fn voice(&self, user: &str, stream: &str) -> bool {
        (self.roles.get(user)).is_none_or(|r| r.screen_stream_id.as_deref() != Some(stream))
    }
    /// Classify only tracks that playback has already admitted. The bot flag
    /// comes from the ordered roster, never a peer's self-reported state.
    pub fn stereo(&self, user: &str, stream: &str, watching: Option<&Track>) -> bool {
        self.seated.get(user).is_some_and(|s| s.bot)
            || watching
                .is_some_and(|t| t.source == Source::Screen && t.user == user && t.stream == stream)
    }
    pub fn playback(
        &self,
        tracks: &[Value],
        screen: Option<&Track>,
    ) -> HashMap<String, (String, String)> {
        if self.encrypted && !self.ready() {
            return HashMap::new();
        }
        let video: HashSet<_> = tracks
            .iter()
            .filter(|v| v["kind"] == "video")
            .map(|v| (v["userId"].as_str(), v["streamId"].as_str()))
            .collect();
        let mut active = HashMap::new();
        for t in tracks.iter().filter(|t| t["kind"] == "audio") {
            let (Some(mid), Some(user), Some(stream)) = (
                t["mid"].as_str(),
                t["userId"].as_str(),
                t["streamId"].as_str(),
            ) else {
                continue;
            };
            let Some(seat) = self.seated.get(user) else {
                continue;
            };
            if stream.is_empty() {
                continue;
            }
            let role = self.roles.get(user);
            if role.is_some_and(|r| r.encrypted.unwrap_or(false) != self.encrypted) {
                continue;
            }
            if role.and_then(|r| r.screen_stream_id.as_deref()) == Some(stream) {
                // Screen audio has its own mute state. Only subscribe after the
                // exact seated owner and active video stream were selected.
                if !screen.is_some_and(|t| {
                    t.source == Source::Screen
                        && t.user == user
                        && t.stream == stream
                        && tracks.iter().any(|entry| {
                            entry["kind"] == "video"
                                && entry["userId"] == user
                                && entry["streamId"] == stream
                                && entry["mid"] == t.mid
                        })
                }) {
                    continue;
                }
            } else if seat.muted
                || (video.contains(&(Some(user), Some(stream)))
                    && role.and_then(|r| r.camera_stream_id.as_deref()) != Some(stream))
            {
                continue;
            }
            active.insert(mid.to_owned(), (user.to_owned(), stream.to_owned()));
        }
        active
    }
}
#[test]
fn bot_audio_uses_stereo_without_a_screen_and_obeys_the_latest_roster() {
    let mut d = Directory::default();
    let roster = |sequence, participants: Value| {
        json!({"name":"VoiceParticipantChanged","data":{
        "channelId":"room","sequence":sequence,"participants":participants}})
    };
    let both = |seq, muted: bool| {
        roster(
            seq,
            json!([
        {"userId":"b","displayName":"Music","muted":muted,"bot":true},
        {"userId":"p","displayName":"Music","muted":false}]),
        )
    };
    let tracks = ["b", "p"].map(|id| json!({"userId":id,"kind":"audio","mid":id,"streamId":"s"}));
    d.receive(&both(2, false)).unwrap();
    d.receive(&roster(1, json!([]))).unwrap();
    assert_eq!(d.playback(&tracks, None).len(), 2);
    assert!(d.stereo("b", "s", None));
    assert!(!d.stereo("p", "s", None));
    d.receive(&both(3, true)).unwrap();
    assert!(!d.playback(&tracks, None).contains_key("b"));
    d.receive(&roster(4, json!([]))).unwrap();
    assert!(!d.stereo("b", "s", None));
}
#[test]
fn camera_mic_screen_audio_and_revocation() {
    let mut directory = Directory::default();
    let tracks = [
        ("a", "voice", "audio"),
        ("v", "voice", "video"),
        ("share", "screen", "video"),
        ("b", "screen", "audio"),
    ]
    .map(|(mid, stream, kind)| json!({"userId":"a","kind":kind,"mid":mid,"streamId":stream}));
    let state = json!({"name":"VoiceSignal","data":{"fromUserId":"a","protocolVersion":1,"kind":"state","payload":json!({"cameraStreamId":"voice","screenStreamId":"screen"}).to_string()}});
    let snapshot = |seq, members: Value| json!({"name":"VoiceParticipantChanged","data":{"channelId":"room","sequence":seq,"participants":members}});
    let joined = snapshot(2, json!([{"userId":"a","displayName":"A","muted":false}]));
    directory.receive(&state).unwrap();
    assert!(directory.playback(&tracks, None).is_empty());
    directory.receive(&joined).unwrap();
    let playing = directory.playback(&tracks, None);
    assert_eq!(playing.len(), 1);
    assert!(playing.contains_key("a"));
    let mut screen = directory
        .video(&tracks)
        .into_iter()
        .find(|t| t.source == Source::Screen)
        .unwrap();
    assert!(directory.playback(&tracks, Some(&screen)).contains_key("b"));
    screen.user = "other".into();
    assert!(!directory.playback(&tracks, Some(&screen)).contains_key("b"));
    screen.user = "a".into();
    directory.seated.get_mut("a").unwrap().muted = true;
    let muted = directory.playback(&tracks, Some(&screen));
    assert!(muted.contains_key("b") && !muted.contains_key("a"));
    directory.receive(&snapshot(3, json!([]))).unwrap();
    directory.receive(&joined).unwrap();
    assert!(directory.playback(&tracks, None).is_empty());
    directory
        .receive(&snapshot(4, joined["data"]["participants"].clone()))
        .unwrap();
    assert!(directory.playback(&tracks, None).is_empty());
}
/// Watchers count for the stream its owner shares now, yours included.
#[test]
fn says_who_watches_whose_screen() {
    let mut directory = Directory::default();
    let people =
        ["me", "a", "b", "c"].map(|id| json!({"userId":id,"displayName":id,"muted":false}));
    directory
        .receive(&json!({"name":"VoiceParticipantChanged","data":{"channelId":"r","sequence":1,"participants":people}}))
        .unwrap();
    let mut says = |user: &str, screen: Option<&str>, watching: Value| {
        let state = json!({"screenStreamId":screen,"watching":watching}).to_string();
        let data = json!({"fromUserId":user,"protocolVersion":1,"kind":"state","payload":state});
        directory
            .receive(&json!({"name":"VoiceSignal","data":data}))
            .unwrap();
        let own = Some(("me", "screen-2"));
        (directory.watchers(None), directory.watchers(own))
    };
    let mine = json!({"userId":"me","streamId":"screen-2"});
    says("a", Some("s1"), Value::Null);
    says("c", None, json!({"userId":"a","streamId":"s1"}));
    says("d", None, json!({"userId":"a","streamId":"s1"}));
    let (others, all) = says("b", None, mine);
    let of = |owner: &str, who: &[&str]| {
        let who = who.iter().map(|w| w.to_string()).collect::<Vec<_>>();
        (owner.to_string(), who)
    };
    // Whoever is not seated watches nothing, and nobody watches your screen
    // while you share none.
    assert_eq!(others, [of("a", &["c"])].into());
    assert_eq!(all, [of("a", &["c"]), of("me", &["b"])].into());
    let (both, _) = says("b", None, json!({"userId":"a","streamId":"s1"}));
    assert_eq!(both, [of("a", &["b", "c"])].into());
    // A new share is watched by nobody until they say so.
    let (fresh, _) = says("a", Some("s2"), Value::Null);
    assert!(fresh.is_empty());
}
/// Watching that makes no sense costs nobody their camera or screen.
#[test]
fn a_malformed_watching_leaves_the_rest_of_the_state() {
    let tracks = ["cam", "share"]
        .map(|stream| json!({"userId":"a","kind":"video","mid":stream,"streamId":stream}));
    let people = ["a", "b"].map(|id| json!({"userId":id,"displayName":id,"muted":false}));
    for watching in [
        json!({"userId":7}),
        json!({"userId":"b"}),
        json!({"userId":"b","streamId":null}),
        json!("b"),
        json!([]),
    ] {
        let mut directory = Directory::default();
        directory
            .receive(&json!({"name":"VoiceParticipantChanged","data":{"channelId":"r","sequence":1,"participants":people}}))
            .unwrap();
        let state = json!({"muted":true,"cameraStreamId":"cam","screenStreamId":"share","watching":watching});
        let data = json!({"fromUserId":"a","protocolVersion":1,"kind":"state","payload":state.to_string()});
        directory
            .receive(&json!({"name":"VoiceSignal","data":data}))
            .unwrap();
        let sources = directory.video(&tracks).into_iter().map(|t| t.source);
        let shown: Vec<_> = sources.collect();
        assert_eq!(shown, [Source::Camera, Source::Screen], "{watching}");
        assert!(directory.watchers(None).is_empty(), "{watching}");
    }
}
/// Whose media does not open: by section, and everything of somebody who
/// takes part another way than this side does.
#[test]
fn says_whose_sound_or_picture_does_not_open() {
    let mut directory = Directory::new("a".into(), true);
    let tracks = [
        ("m", "a", "audio"),
        ("c", "a", "video"),
        ("n", "b", "audio"),
    ]
    .map(|(mid, user, kind)| json!({"userId":user,"kind":kind,"mid":mid,"streamId":kind}));
    let roster = |sequence, users: &[&str]| {
        let people: Vec<_> = (users.iter())
            .map(|id| json!({"userId":id,"displayName":"A","muted":false}))
            .collect();
        json!({"name":"VoiceParticipantChanged","data":{"channelId":"dm","sequence":sequence,"participants":people}})
    };
    let state = |encrypted, camera: Option<&str>| json!({"name":"VoiceSignal","data":{"fromUserId":"a","protocolVersion":1,"kind":"state","payload":json!({"cameraStreamId":camera,"encrypted":encrypted}).to_string()}});
    let none = |_: &str| false;
    // Nobody is seated yet, so nothing of theirs is missed.
    assert!(directory.sealed(&tracks, |_| true).is_empty());
    directory.receive(&roster(1, &["me", "a"])).unwrap();
    directory.receive(&state(true, None)).unwrap();
    assert!(directory.sealed(&tracks, none).is_empty());
    let of = |sealed: BTreeMap<String, Sealed>| {
        assert!(sealed.keys().all(|user| user == "a"));
        sealed.get("a").map(|s| (s.audio, s.video))
    };
    let failing = |mid: &'static str| move |at: &str| at == mid;
    assert_eq!(
        of(directory.sealed(&tracks, failing("m"))),
        Some((true, false))
    );
    assert_eq!(
        of(directory.sealed(&tracks, failing("c"))),
        Some((false, true))
    );
    assert_eq!(of(directory.sealed(&tracks, |_| true)), Some((true, true)));
    // They do not encrypt: their sound is missed, their picture once on.
    directory.receive(&state(false, None)).unwrap();
    assert_eq!(of(directory.sealed(&tracks, none)), Some((true, false)));
    directory.receive(&state(false, Some("cam"))).unwrap();
    assert_eq!(of(directory.sealed(&tracks, none)), Some((true, true)));
    // They left.
    directory.receive(&roster(2, &["me"])).unwrap();
    assert!(directory.sealed(&tracks, none).is_empty());
}
