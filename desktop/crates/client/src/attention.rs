//! What may be told outside the window: one transient event for a live
//! channel post, and one for a new entry of the account's inbox. No history
//! and no edits.
#[cfg(target_os = "macos")]
pub mod macos;

use crate::{ResultWire, chat_ops::agenda::Notification, http};
use serde::Deserialize;
use serde_json::Value;
#[derive(Clone, Default, Deserialize, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub muted_channel_ids: Option<Vec<Option<String>>>,
    pub desktop_notifications: bool,
    pub mention_popups: bool,
    pub message_sound: bool,
    pub mentions_only: bool,
    pub call_ringtone: bool,
    /// The account's push notices: private messages, events and mentions
    /// while the app is away.
    pub push_notifications: bool,
}
pub struct Post {
    pub id: String,
    /// The name the author is shown under.
    pub author: String,
    pub channel: String,
    pub content: String,
    pub everyone: bool,
    pub here: bool,
    pub marked: bool,
}
impl std::fmt::Debug for Post {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Channel post")
    }
}
impl Post {
    pub(crate) fn live(data: &Value, user: &str) -> Option<Self> {
        if data["author"]["id"].as_str()? == user {
            return None;
        }
        Some(Self {
            id: data["id"].as_str()?.into(),
            author: data["author"]["displayName"].as_str()?.into(),
            channel: data["channelId"].as_str()?.into(),
            content: data["content"].as_str()?.into(),
            everyone: data["mentionsEveryone"] == true,
            here: data["mentionsHere"] == true,
            marked: !data["integration"].is_null(),
        })
    }
}

/// An inbox entry the hub names: that something of it changed, on any server
/// of the account. What it says is in the list alone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub server: String,
    pub sequence: u64,
}
/// What an unread entry tells of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum News {
    /// Somebody called on the reader in this channel.
    Mention(String),
    /// A bot answered the reader's message in this channel.
    Answer(String),
    /// Something about this event.
    Event(Happening, String),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Happening {
    Reminder,
    Seat,
    Changed,
    Cancelled,
}
impl Entry {
    pub(crate) fn heard(name: &str, data: &Value) -> Option<Self> {
        if name != "NotificationInboxChanged" {
            return None;
        }
        let server = data["serverId"].as_str().filter(|id| http::valid_id(id))?;
        Some(Self {
            server: server.into(),
            sequence: data["sequence"].as_u64()?,
        })
    }
    /// Reads this one entry from its server's list. The hub names an entry
    /// also when it is read or deleted: neither is news.
    pub(crate) async fn read(&self, api: &http::Api) -> ResultWire<Option<News>> {
        #[derive(Deserialize)]
        struct Page {
            items: Vec<Notification>,
        }
        let api = http::Api {
            server: self.server.clone(),
            ..api.clone()
        };
        let list = (api.client)
            .get(format!("{}/api/notifications", api.origin))
            .query(&[("beforeSequence", self.sequence + 1), ("limit", 1)]);
        let page: Page = http::read(api.session(list)).await?;
        Ok(page.items.first().and_then(|entry| self.news(entry)))
    }
    fn news(&self, entry: &Notification) -> Option<News> {
        let (source, target) = (entry.source.as_ref()?, entry.target.as_ref()?);
        if entry.sequence != self.sequence
            || entry.read_at.is_some()
            || (target.server_id.as_ref()).is_some_and(|id| *id != self.server)
        {
            return None;
        }
        match source.package_id.as_str() {
            "stellarr.mention" => {
                let channel = target.channel_id.clone()?;
                Some(match source.module_id.as_str() {
                    "reply" => News::Answer(channel),
                    _ => News::Mention(channel),
                })
            }
            "stellarr.events" => {
                let what = match source.module_id.as_str() {
                    "reminder" => Happening::Reminder,
                    "seat" => Happening::Seat,
                    "changed" => Happening::Changed,
                    "cancelled" => Happening::Cancelled,
                    _ => return None,
                };
                Some(News::Event(what, target.event_id.clone()?))
            }
            _ => None,
        }
    }
}
#[test]
fn an_unread_entry_of_the_named_number_is_news() {
    use serde_json::json;
    let heard = |data: Value| Entry::heard("NotificationInboxChanged", &data);
    let entry = heard(json!({"serverId":"s","sequence":7,"global":false})).unwrap();
    // Everything read at once, and an invitation, name no entry.
    assert_eq!(heard(json!({"serverId":"s","sequence":null})), None);
    assert_eq!(heard(json!({"serverId":"s","global":true})), None);
    let news = |change: Value| {
        let mut row = json!({
            "id":"n","sequence":7,"title":"","body":"","readAt":null,
            "source":{"packageId":"stellarr.events","moduleId":"seat"},
            "target":{"type":"event","serverId":"s","eventId":"e"}
        });
        for (key, value) in change.as_object().unwrap() {
            row[key] = value.clone();
        }
        entry.news(&serde_json::from_value(row).unwrap())
    };
    let event = |what| Some(News::Event(what, "e".into()));
    assert_eq!(news(json!({})), event(Happening::Seat));
    for (module, what) in [
        ("reminder", Happening::Reminder),
        ("changed", Happening::Changed),
        ("cancelled", Happening::Cancelled),
    ] {
        let source = json!({"packageId":"stellarr.events","moduleId":module});
        assert_eq!(news(json!({"source":source})), event(what));
    }
    let mention = json!({
        "source":{"packageId":"stellarr.mention","moduleId":"Nils"},
        "target":{"type":"channel","channelId":"c"}
    });
    assert_eq!(news(mention.clone()), Some(News::Mention("c".into())));
    let mut answer = mention;
    answer["source"]["moduleId"] = "reply".into();
    assert_eq!(news(answer), Some(News::Answer("c".into())));
    // The one before a deleted entry, one already read, another package's.
    assert_eq!(news(json!({"sequence":6})), None);
    assert_eq!(news(json!({"readAt":"2026-12-22T10:00:00Z"})), None);
    assert_eq!(news(json!({"source":{"packageId":"other"}})), None);
}
#[test]
fn own_posts_and_unstamped_text() {
    let v = serde_json::json!({"id":"p","channelId":"c","author":{"id":"a","displayName":"Nils"},"content":"@everyone","mentionsHere":"true","integration":{}});
    assert!(Post::live(&v, "a").is_none());
    let p = Post::live(&v, "b").unwrap();
    assert!(p.marked && !p.here && !p.everyone);
    assert_eq!(p.author, "Nils");
    assert!(!format!("{p:?}").contains("@everyone"));
}

#[cfg(windows)]
pub const APP_ID: &str = "Stellarr.Desktop";
/// Both portable and installed builds use a dedicated per-user WinRT identity.
#[cfg(windows)]
pub fn register() -> bool {
    use windows_sys::{
        Win32::{
            Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS},
            System::Registry::*,
        },
        core::w,
    };
    let key = w!(r"Software\Classes\AppUserModelId\Stellarr.Desktop");
    let display: Vec<_> = "Stellarr Desktop\0".encode_utf16().collect();
    let mut existing = [0u16; 64];
    let mut bytes = std::mem::size_of_val(&existing) as u32;
    // SAFETY: names are NUL terminated. The output capacity is in bytes.
    match unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            w!("DisplayName"),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            existing.as_mut_ptr().cast(),
            &mut bytes,
        )
    } {
        ERROR_FILE_NOT_FOUND => {}
        ERROR_SUCCESS => return existing.get(..bytes as usize / 2) == Some(display.as_slice()),
        _ => return false,
    }
    // SAFETY: NUL terminated names, display length in bytes including NUL.
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            key,
            w!("DisplayName"),
            REG_SZ,
            display.as_ptr().cast(),
            (display.len() * 2) as u32,
        ) == ERROR_SUCCESS
    }
}

#[test]
fn preference_switches_remain_visible() {
    let p:crate::chat_ops::admin::Preferences=serde_json::from_value(serde_json::json!({"reducedMotion":true,"mentionPopups":true,"pushNotifications":true,"mutedChannelIds":[null,"muted"],"theme":"night"})).unwrap();
    assert!(p["reducedMotion"] && p["mentionPopups"] && p["pushNotifications"]);
    assert_eq!(
        p.alerts.muted_channel_ids,
        Some(vec![None, Some("muted".to_owned())])
    );
}
