//! Notification callbacks are scoped to a single live popup. Dropping its
//! receiver invalidates queued callbacks even if the same user signs in again.
use std::{collections::VecDeque, sync::mpsc};
use stellarr_client::{
    Member,
    attention::{Post, Settings},
    voice::memo::Playback,
};
use stellarr_demo::{
    ChatScene,
    language::{self, Locale},
};
use winit::event_loop::EventLoopProxy;
#[cfg(target_os = "linux")]
#[path = "notices/linux.rs"]
mod platform;
#[cfg(windows)]
#[path = "notices/windows.rs"]
mod platform;
#[cfg(not(any(windows, target_os = "linux")))]
mod platform {
    pub(super) struct Handle;
    pub(super) fn show(_: &'static str, reply: super::Reply) -> Option<Handle> {
        reply.send(false);
        None
    }
}
struct Reply {
    wake: EventLoopProxy<crate::Wake>,
    sender: mpsc::SyncSender<bool>,
}
impl Reply {
    fn send(&self, clicked: bool) {
        if self.sender.try_send(clicked).is_ok() {
            let _ = self.wake.send_event(crate::Wake::Client);
        }
    }
}
struct Popup {
    _handle: platform::Handle,
    channel: String,
    result: mpsc::Receiver<bool>,
}
fn label(call: bool) -> &'static str {
    match (call, language::current()) {
        (false, Locale::Pl) => "Masz nową wzmiankę",
        (false, Locale::En) => "You were mentioned",
        (false, Locale::De) => "Du wurdest erwähnt",
        (true, Locale::Pl) => "Połączenie przychodzące",
        (true, Locale::En) => "Incoming call",
        (true, Locale::De) => "Eingehender Anruf",
    }
}
impl Popup {
    fn show(channel: String, call: bool, wake: &EventLoopProxy<crate::Wake>) -> Option<Self> {
        let (sender, result) = mpsc::sync_channel(1);
        let handle = platform::show(
            label(call),
            Reply {
                wake: wake.clone(),
                sender,
            },
        )?;
        Some(Self {
            _handle: handle,
            channel,
            result,
        })
    }
}
#[derive(Default)]
pub struct Notices {
    pub settings: Settings,
    pub hidden: bool,
    pub away: bool,
    recent: VecDeque<String>,
    mention: Option<Popup>,
    tick: Option<Playback>,
    call: Option<Popup>,
    ringing: Option<String>,
    ringtone: Option<Playback>,
    attempted: bool,
    audio_attempted: bool,
    last_popup: Option<std::time::Instant>,
}
#[derive(Debug, Default, PartialEq)]
struct Decision {
    popup: bool,
    sound: bool,
}
fn decide(s: &Settings, p: &Post, me: &Member, away: bool, open: bool) -> Decision {
    if s.muted_channel_ids
        .as_ref()
        .is_none_or(|ids| ids.iter().flatten().any(|id| id == &p.channel))
    {
        return Decision::default();
    }
    let called = !p.marked
        && (p.everyone
            || p.here && me.presence != "offline" && me.presence != "invisible"
            || stellarr_demo::mentions(&p.content, &me.username));
    Decision {
        popup: away && s.mention_popups && called && !me.username.is_empty(),
        sound: s.message_sound && (called || !s.mentions_only && !open),
    }
}
impl Notices {
    pub fn post(
        &mut self,
        p: Post,
        me: &Member,
        chat: &mut ChatScene,
        open: bool,
        wake: &EventLoopProxy<crate::Wake>,
    ) {
        if self.recent.contains(&p.id) {
            return;
        }
        if self.recent.len() == 256 {
            self.recent.pop_front();
        }
        let decision = decide(&self.settings, &p, me, self.away, open);
        self.recent.push_back(p.id);
        if decision.sound && self.tick.as_mut().is_none_or(|a| a.poll().is_some()) {
            self.tick = chat.voice.as_ref().and_then(|v| v.alert(false).ok());
        }
        if decision.popup
            && self
                .last_popup
                .is_none_or(|t| t.elapsed() >= std::time::Duration::from_millis(500))
        {
            self.last_popup = Some(std::time::Instant::now());
            self.mention = Popup::show(p.channel, false, wake);
            if self.mention.is_none() {
                chat.notice(label(false))
            }
        }
    }
    pub fn sync(&mut self, chat: &mut ChatScene, wake: &EventLoopProxy<crate::Wake>) {
        if !self.settings.mention_popups
            || self.mention.as_ref().is_some_and(|p| {
                self.settings
                    .muted_channel_ids
                    .as_ref()
                    .is_none_or(|ids| ids.iter().flatten().any(|id| id == &p.channel))
            })
        {
            self.mention = None;
        }
        let current = chat.ringing_channel();
        if self.ringing.as_deref() != current {
            self.ringing = current.map(str::to_owned);
            self.audio_attempted = false;
            self.ringtone = None;
            self.call = None;
            self.attempted = false;
        }
        if !self.settings.call_ringtone {
            self.audio_attempted = false;
            self.ringtone = None
        }
        if !self.hidden || !self.settings.desktop_notifications {
            self.call = None;
            self.attempted = false
        }
        let Some(channel) = &self.ringing else { return };
        if self.settings.call_ringtone && !self.audio_attempted {
            self.audio_attempted = true;
            self.ringtone = chat.voice.as_ref().and_then(|v| v.alert(true).ok());
        }
        if self.hidden && self.settings.desktop_notifications && !self.attempted {
            self.attempted = true;
            self.call = Popup::show(channel.clone(), true, wake);
        }
    }
    pub fn take_click(&mut self, chat: &mut ChatScene) -> Option<(bool, String)> {
        for (call, slot) in [(true, &mut self.call), (false, &mut self.mention)] {
            if let Some(p) = slot
                && let Ok(clicked) = p.result.try_recv()
            {
                let channel = slot.take()?.channel;
                if clicked {
                    return Some((call, channel));
                }
                chat.notice(label(call))
            }
        }
        None
    }
}
#[test]
fn web_delivery_rules() {
    let mut s = Settings {
        muted_channel_ids: Some(vec![]),
        mention_popups: true,
        message_sound: true,
        mentions_only: true,
        ..Default::default()
    };
    let mut me = Member {
        username: "ada".into(),
        ..Default::default()
    };
    let mut p = Post {
        id: "p".into(),
        channel: "c".into(),
        content: "@everyone".into(),
        everyone: false,
        here: false,
        marked: false,
    };
    assert_eq!(decide(&s, &p, &me, true, true), Decision::default());
    p.here = true;
    assert_eq!(
        decide(&s, &p, &me, false, true),
        Decision {
            popup: false,
            sound: true
        }
    );
    me.presence = "offline".into();
    assert_eq!(decide(&s, &p, &me, true, false), Decision::default());
    p.everyone = true;
    assert_eq!(
        decide(&s, &p, &me, true, true),
        Decision {
            popup: true,
            sound: true
        }
    );
    p.marked = true;
    p.content = "@ada".into();
    assert_eq!(decide(&s, &p, &me, true, false), Decision::default());
    s.mentions_only = false;
    assert_eq!(
        decide(&s, &p, &me, true, false),
        Decision {
            popup: false,
            sound: true
        }
    );
    s.muted_channel_ids = Some(vec![Some("c".into())]);
    p.marked = false;
    assert_eq!(decide(&s, &p, &me, true, false), Decision::default());
}
