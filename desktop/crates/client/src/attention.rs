//! One transient event for a live channel post. No history, edits or DMs.
use serde::Deserialize;
#[derive(Clone, Default, Deserialize, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub muted_channel_ids: Option<Vec<Option<String>>>,
    pub desktop_notifications: bool,
    pub mention_popups: bool,
    pub message_sound: bool,
    pub mentions_only: bool,
    pub call_ringtone: bool,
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
    pub(crate) fn live(data: &serde_json::Value, user: &str) -> Option<Self> {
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
    let p:crate::chat_ops::admin::Preferences=serde_json::from_value(serde_json::json!({"reducedMotion":true,"mentionPopups":true,"mutedChannelIds":[null,"muted"],"theme":"night"})).unwrap();
    assert!(p["reducedMotion"] && p["mentionPopups"]);
    assert_eq!(
        p.alerts.muted_channel_ids,
        Some(vec![None, Some("muted".to_owned())])
    );
}
