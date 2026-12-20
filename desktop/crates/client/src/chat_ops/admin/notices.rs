//! Account mutes span servers. Only change the selected channel in a fresh list.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Personal,
    Defaults,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Edit {
    Mute(String, bool),
    AllMessages(bool),
    MentionsOnly(bool),
    VoiceJoinSound(bool),
    ServerMuted(bool),
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Defaults {
    pub all_messages: bool,
    pub mentions_only: bool,
    pub voice_join_sound: bool,
    pub server_muted: bool,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Settings {
    muted_channel_ids: Vec<Option<String>>,
}
#[derive(Debug, Deserialize)]
struct Me {
    id: String,
    preferences: Settings,
}
#[derive(Debug)]
pub struct View {
    pub defaults: Option<Defaults>,
    pub channels: Vec<(Room, bool)>,
}
fn patch(source: Source, channels: &[Room], settings: &Settings, edit: Edit) -> ResultWire<Value> {
    if let Edit::Mute(id, muted) = edit {
        if !channels.iter().any(|r| r.id == id) {
            return Err(INVALID);
        }
        let mut ids: Vec<_> = settings
            .muted_channel_ids
            .iter()
            .flatten()
            .filter(|v| {
                **v != id && (source == Source::Personal || channels.iter().any(|r| r.id == **v))
            })
            .collect();
        if muted {
            ids.push(&id)
        }
        return Ok(json!({"mutedChannelIds":ids}));
    }
    if source != Source::Defaults {
        return Err(INVALID);
    }
    Ok(match edit {
        Edit::AllMessages(on) => json!({"allMessages":on}),
        Edit::MentionsOnly(on) => json!({"mentionsOnly":on}),
        Edit::VoiceJoinSound(on) => json!({"voiceJoinSound":on}),
        Edit::ServerMuted(on) => json!({"serverMuted":on}),
        Edit::Mute(..) => return Err(INVALID),
    })
}
pub(super) async fn execute(
    api: &Api,
    scope: &Scope,
    source: Source,
    edit: Option<Edit>,
) -> ResultWire<View> {
    let channels = access::menu(api, scope).await?.channels;
    let url = |path: &str| format!("{}/api/{path}", api.origin);
    let server = url("admin/notifications");
    let (settings, defaults) = match source {
        Source::Personal => {
            let me: Me = read(api.session(api.client.get(url("me")))).await?;
            if me.id != scope.user_id {
                return Err(INVALID);
            }
            let settings = if let Some(edit) = edit {
                let body = patch(source, &channels, &me.preferences, edit)?;
                read(api.session(api.client.patch(url("me/preferences")).json(&body))).await?
            } else {
                me.preferences
            };
            (settings, None)
        }
        Source::Defaults => {
            let mut data: Value = read(api.session(api.client.get(&server))).await?;
            if let Some(edit) = edit {
                let current: Settings = serde_json::from_value(data).map_err(|_| INVALID)?;
                let body = patch(source, &channels, &current, edit)?;
                data = read(api.session(api.client.patch(server).json(&body))).await?;
            }
            (
                serde_json::from_value(data.clone()).map_err(|_| INVALID)?,
                Some(serde_json::from_value(data).map_err(|_| INVALID)?),
            )
        }
    };
    let muted: std::collections::HashSet<_> =
        settings.muted_channel_ids.into_iter().flatten().collect();
    Ok(View {
        defaults,
        channels: channels
            .into_iter()
            .map(|r| {
                let value = muted.contains(&r.id);
                (r, value)
            })
            .collect(),
    })
}

#[test]
fn own_mutes_keep_other_servers_and_reject_admin_flags() {
    let settings = Settings {
        muted_channel_ids: vec![Some("elsewhere".into())],
    };
    let rooms = [Room {
        id: "a".into(),
        section_id: None,
        name: "Room".into(),
        topic: String::new(),
        user_limit: 0,
        kind: "text".into(),
    }];
    assert_eq!(
        patch(
            Source::Personal,
            &rooms,
            &settings,
            Edit::Mute("a".into(), true)
        )
        .unwrap(),
        json!({"mutedChannelIds":["elsewhere","a"]})
    );
    assert!(patch(Source::Personal, &rooms, &settings, Edit::ServerMuted(true)).is_err());
    assert!(
        patch(
            Source::Defaults,
            &rooms,
            &settings,
            Edit::Mute("elsewhere".into(), false)
        )
        .is_err()
    );
}
