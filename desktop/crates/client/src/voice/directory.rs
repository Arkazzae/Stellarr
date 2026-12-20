//! Reconcile out-of-order SFU directories, participant snapshots and voice
//! state. Audio sharing a video stream is ambiguous until its owner names it.
use super::*;
use std::collections::HashSet;

#[derive(Default)]
pub(super) struct Directory {
    seq: Option<i64>,
    pub joined: bool,
    seated: HashMap<String, bool>,
    roles: HashMap<String, State>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct State {
    camera_stream_id: Option<String>,
    screen_stream_id: Option<String>,
    #[serde(default)]
    encrypted: bool,
}
impl Directory {
    pub fn paired(&self) -> bool {
        self.seated.len() == 2
    }
    pub fn encrypted(&self) -> bool {
        self.roles.values().any(|r| r.encrypted)
    }
    // The hub never reflects our own state. Wait for the peer to explicitly
    // announce a plain call before accepting or sending private media.
    pub fn ready(&self) -> bool {
        self.paired()
            && self
                .roles
                .iter()
                .any(|(id, r)| self.seated.contains_key(id) && !r.encrypted)
    }
    pub fn receive(&mut self, frame: &Value) -> ResultWire<()> {
        let data = &frame["data"];
        match frame["name"].as_str() {
            Some("VoiceParticipantChanged") => {
                let roster: Roster = serde_json::from_value(data.clone()).map_err(|_| INVALID)?;
                if self.seq.is_none_or(|n| n < roster.sequence) {
                    self.seq = Some(roster.sequence);
                    self.joined |= roster
                        .participants
                        .iter()
                        .any(|m| !self.seated.contains_key(&m.user_id));
                    self.seated = roster
                        .participants
                        .into_iter()
                        .map(|m| (m.user_id, m.muted))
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
    pub fn microphones(&self, tracks: &[Value]) -> HashMap<String, (String, String)> {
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
            if self.seated.get(user) != Some(&false) || stream.is_empty() {
                continue;
            }
            let role = self.roles.get(user);
            if role.is_some_and(|r| r.encrypted || r.screen_stream_id.as_deref() == Some(stream)) {
                continue;
            }
            if video.contains(&(Some(user), Some(stream)))
                && role.and_then(|r| r.camera_stream_id.as_deref()) != Some(stream)
            {
                continue;
            }
            active.insert(mid.to_owned(), (user.to_owned(), stream.to_owned()));
        }
        active
    }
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
    assert!(directory.microphones(&tracks).is_empty());
    directory.receive(&joined).unwrap();
    let playing = directory.microphones(&tracks);
    assert_eq!(playing.len(), 1);
    assert!(playing.contains_key("a"));
    directory.receive(&snapshot(3, json!([]))).unwrap();
    directory.receive(&joined).unwrap();
    assert!(directory.microphones(&tracks).is_empty());
    directory
        .receive(&snapshot(4, joined["data"]["participants"].clone()))
        .unwrap();
    assert!(directory.microphones(&tracks).is_empty());
}
