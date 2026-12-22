//! What the app tells the person outside its window. Which words go out is
//! `stellarr_demo::alerts`' to say, how they are shown the platform's; here
//! is when. A popup's answer belongs to that popup alone: letting go of it
//! takes the notification back and drops an answer still on its way, even if
//! the same person signs in again.
use std::{
    collections::VecDeque,
    sync::{Arc, mpsc},
};
use stellarr_client::{
    Member,
    attention::{Entry, News, Post, Settings},
    social,
    voice::memo::Playback,
};
use stellarr_demo::{
    ChatScene, PopupAsk, Popups,
    alerts::{self, Words},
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
    pub(super) fn show(_: super::Notice, reply: super::Reply) -> Option<Handle> {
        reply.send(super::Fate::Failed);
        None
    }
    pub(super) fn probe(answer: super::Answer) {
        answer.send(super::Popups::Missing)
    }
    pub(super) fn settle(_: std::time::Duration) {}
}
/// Takes back what is still up before the process goes: some desktops keep
/// a call's notification until it is answered.
pub fn settle(patience: std::time::Duration) {
    platform::settle(patience)
}
/// One notification for the system to show.
#[derive(Clone, Debug)]
struct Notice {
    words: Words,
    /// Stays up until it is taken back, as the web's call does.
    stays: bool,
}
/// What became of a popup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fate {
    Opened,
    Gone,
    Failed,
}
/// Brings the window's own thread to read an answer.
type Wake = Arc<dyn Fn() + Send + Sync>;
fn waker(wake: &EventLoopProxy<crate::Wake>) -> Wake {
    let wake = wake.clone();
    Arc::new(move || {
        let _ = wake.send_event(crate::Wake::Client);
    })
}
#[derive(Clone)]
struct Reply {
    wake: Wake,
    sender: mpsc::SyncSender<Fate>,
}
impl Reply {
    fn send(&self, fate: Fate) {
        if self.sender.try_send(fate).is_ok() {
            (self.wake)()
        }
    }
}
/// What the system said when asked whether it shows notifications.
struct Answer {
    wake: Wake,
    sender: mpsc::SyncSender<Popups>,
}
impl Answer {
    fn send(&self, state: Popups) {
        if self.sender.try_send(state).is_ok() {
            (self.wake)()
        }
    }
}
struct Popup {
    _handle: platform::Handle,
    result: mpsc::Receiver<Fate>,
}
impl Popup {
    fn show(words: Words, stays: bool, wake: &EventLoopProxy<crate::Wake>) -> Option<Self> {
        let (sender, result) = mpsc::sync_channel(1);
        let handle = platform::show(
            Notice { words, stays },
            Reply {
                wake: waker(wake),
                sender,
            },
        )?;
        Some(Self {
            _handle: handle,
            result,
        })
    }
    /// What became of it, once. A platform that let go of it without a word
    /// has nothing up any more.
    fn fate(&self) -> Option<Fate> {
        match self.result.try_recv() {
            Ok(fate) => Some(fate),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Fate::Gone),
        }
    }
}
/// Where a click on a notification leads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// The conversation that rings.
    Call(String),
    /// A text channel and the server it is on.
    Channel { server: String, id: String },
    /// A private conversation.
    Direct(String),
    /// An event and the server it is on.
    Event { server: String, id: String },
}
/// The conversation somebody else's message came to. A line about the
/// conversation itself, such as its encryption, is nobody's message. This is
/// all a notice learns of a private one: its words may have been decrypted
/// on this device and never leave the window.
pub fn conversation(message: &social::Message, me: &str) -> Option<String> {
    (message.author.id != me && message.system.is_none()).then(|| message.channel_id.clone())
}
/// How many messages stay up at once: past it the oldest goes, as the
/// systems' own lists do.
const LIVE: usize = 20;
#[derive(Default)]
pub struct Notices {
    pub settings: Settings,
    pub hidden: bool,
    pub away: bool,
    recent: VecDeque<String>,
    /// The inbox entries looked at.
    entries: VecDeque<Entry>,
    /// The messages told about, oldest first.
    messages: VecDeque<(Place, Popup)>,
    tick: Option<Playback>,
    call: Option<(Place, Popup)>,
    ringing: Option<String>,
    ringtone: Option<Playback>,
    attempted: bool,
    audio_attempted: bool,
    /// The settings' test, in a slot of its own: nothing hides it early.
    test: Option<Popup>,
    popups: Popups,
    probe: Option<mpsc::Receiver<Popups>>,
}
#[derive(Debug, Default, PartialEq)]
struct Decision {
    popup: bool,
    sound: bool,
}
/// Whether nothing of this channel is told: it is muted, or the preferences
/// have not arrived.
fn muted(s: &Settings, channel: &str) -> bool {
    s.muted_channel_ids
        .as_ref()
        .is_none_or(|ids| ids.iter().flatten().any(|id| id == channel))
}
fn decide(s: &Settings, p: &Post, me: &Member, away: bool, open: bool) -> Decision {
    if muted(s, &p.channel) {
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
/// Whether what the server's push tells is told here: the app is away and the
/// account has push notices on. The web enrols the browser for them; this
/// app hears of the same things while it runs and shows them itself.
fn pushed(s: &Settings, away: bool) -> bool {
    away && s.push_notifications
}
/// What an inbox entry of this server tells, `here` when that is the server
/// the app shows.
fn told(s: &Settings, news: News, server: String, here: bool) -> Option<(Place, Words)> {
    match news {
        // The open server's channels tell their mentions themselves, with
        // who and what; the entry would say the same thing again.
        News::Mention(id) => (!here && s.mention_popups && !muted(s, &id))
            .then(|| (Place::Channel { server, id }, alerts::mention_elsewhere())),
        News::Event(what, id) => Some((Place::Event { server, id }, alerts::event(what))),
    }
}
impl Notices {
    /// The app shows another server, or nothing for a while: a call is told
    /// again there, and what is already in the system's list stays.
    pub fn pause(&mut self) {
        self.call = None;
        self.ringing = None;
        self.ringtone = None;
        self.tick = None;
        self.attempted = false;
        self.audio_attempted = false;
    }
    /// A private message came, to be read later.
    pub fn direct(&mut self, conversation: String, wake: &EventLoopProxy<crate::Wake>) {
        if !pushed(&self.settings, self.away) {
            return;
        }
        // The words are the same every time, so the newest stands for all.
        let place = Place::Direct(conversation);
        self.messages.retain(|(p, _)| *p != place);
        self.tell(place, alerts::private_message(), wake);
    }
    /// Whether to read this inbox entry: once, and only where it could be
    /// told. The hub names it again when it is read or deleted.
    pub fn asks(&mut self, entry: &Entry) -> bool {
        if self.entries.contains(entry) {
            return false;
        }
        if self.entries.len() == 256 {
            self.entries.pop_front();
        }
        self.entries.push_back(entry.clone());
        pushed(&self.settings, self.away)
    }
    /// What such an entry turned out to say.
    pub fn news(
        &mut self,
        news: News,
        server: String,
        here: bool,
        wake: &EventLoopProxy<crate::Wake>,
    ) {
        if pushed(&self.settings, self.away)
            && let Some((place, words)) = told(&self.settings, news, server, here)
        {
            self.tell(place, words, wake);
        }
    }
    /// A message that just arrived in the channel at `index` of the open
    /// server.
    pub fn post(
        &mut self,
        p: Post,
        me: &Member,
        chat: &mut ChatScene,
        (server, index): (&str, usize),
        wake: &EventLoopProxy<crate::Wake>,
    ) {
        if self.recent.contains(&p.id) {
            return;
        }
        if self.recent.len() == 256 {
            self.recent.pop_front();
        }
        let open = chat.alert_channel_open(index);
        let decision = decide(&self.settings, &p, me, self.away, open);
        // A sound played again starts over, as the web's clip does.
        if decision.sound {
            self.tick = chat.voice.as_mut().and_then(|v| v.alert(false).ok());
        }
        if decision.popup {
            let words = alerts::mention(&p.author, chat.alert_channel_name(index), &p.content);
            let place = Place::Channel {
                server: server.into(),
                id: p.channel,
            };
            self.tell(place, words, wake);
        }
        self.recent.push_back(p.id);
    }
    /// Where the system shows nothing, nothing is said: the inbox and the
    /// unread counts carry it, as on the web.
    fn tell(&mut self, place: Place, words: Words, wake: &EventLoopProxy<crate::Wake>) {
        if let Some(popup) = Popup::show(words, false, wake) {
            if self.messages.len() == LIVE {
                self.messages.pop_front();
            }
            self.messages.push_back((place, popup));
        }
    }
    pub fn sync(&mut self, chat: &mut ChatScene, wake: &EventLoopProxy<crate::Wake>) {
        // What the person no longer wants told is taken back.
        let settings = &self.settings;
        self.messages.retain(|(place, _)| match place {
            Place::Channel { id, .. } => settings.mention_popups && !muted(settings, id),
            Place::Direct(_) | Place::Event { .. } => settings.push_notifications,
            Place::Call(_) => true,
        });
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
            self.ringtone = chat.voice.as_mut().and_then(|v| v.alert(true).ok());
        }
        if self.hidden
            && self.settings.desktop_notifications
            && !self.attempted
            && let Some(caller) = chat.alert_caller()
        {
            self.attempted = true;
            self.call = Popup::show(alerts::calling(caller), true, wake)
                .map(|popup| (Place::Call(channel.clone()), popup));
        }
    }
    /// Does what the settings asked of the system's notifications.
    pub fn ask(&mut self, ask: PopupAsk, wake: &EventLoopProxy<crate::Wake>) {
        if let PopupAsk::Test(text) = ask {
            let words = Words {
                title: "Stellarr".into(),
                body: text.into(),
            };
            self.test = Popup::show(words, false, wake);
            if self.test.is_none() {
                self.popups = Popups::Missing;
            }
        }
        // After a test the system knows the app, so its answer is current.
        let (sender, rx) = mpsc::sync_channel(1);
        self.probe = Some(rx);
        platform::probe(Answer {
            wake: waker(wake),
            sender,
        });
    }
    /// What the settings show about the system's notifications. A test the
    /// system could not show means it shows none; a click on one opens nothing.
    pub fn popups(&mut self) -> Popups {
        if let Some(rx) = &self.probe
            && let Ok(state) = rx.try_recv()
        {
            self.popups = state;
            self.probe = None;
        }
        if let Some(fate) = self.test.as_ref().and_then(Popup::fate) {
            if fate == Fate::Failed {
                self.popups = Popups::Missing;
            }
            self.test = None;
        }
        self.popups
    }
    /// Where the person asked to go by clicking a notification.
    pub fn take_click(&mut self) -> Option<Place> {
        if let Some(fate) = self.call.as_ref().and_then(|(_, p)| p.fate()) {
            let (place, _) = self.call.take()?;
            if fate == Fate::Opened {
                return Some(place);
            }
        }
        let mut opened = None;
        self.messages.retain(|(place, popup)| match popup.fate() {
            None => true,
            Some(fate) => {
                if fate == Fate::Opened {
                    opened = Some(place.clone());
                }
                false
            }
        });
        opened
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
        author: "Nils".into(),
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
#[test]
fn what_came_while_away_is_told_once_and_only_with_push_on() {
    use stellarr_client::attention::Happening;
    let mut n = Notices::default();
    let entry = |sequence| Entry {
        server: "s".into(),
        sequence,
    };
    // Neither in front nor with push off, and not later either.
    n.settings.push_notifications = true;
    assert!(!n.asks(&entry(1)));
    n.away = true;
    assert!(!n.asks(&entry(1)));
    n.settings.push_notifications = false;
    assert!(!n.asks(&entry(2)));
    n.settings.push_notifications = true;
    assert!(n.asks(&entry(3)));
    // Named again when it is read or deleted.
    assert!(!n.asks(&entry(3)));

    let s = &mut n.settings;
    s.mention_popups = true;
    s.muted_channel_ids = Some(vec![Some("quiet".into())]);
    let mention = |s: &Settings, id: &str, here| {
        told(s, News::Mention(id.into()), "s".into(), here).map(|(place, _)| place)
    };
    let place = Place::Channel {
        server: "s".into(),
        id: "loud".into(),
    };
    assert_eq!(mention(s, "loud", false), Some(place));
    // On the open server the message itself has told it.
    assert_eq!(mention(s, "loud", true), None);
    assert_eq!(mention(s, "quiet", false), None);
    s.mention_popups = false;
    assert_eq!(mention(s, "loud", false), None);
    // An event has no mute and no other source.
    for here in [true, false] {
        let news = News::Event(Happening::Seat, "e".into());
        let place = Place::Event {
            server: "s".into(),
            id: "e".into(),
        };
        let (at, words) = told(s, news, "s".into(), here).unwrap();
        assert_eq!((at, words), (place, alerts::event(Happening::Seat)));
    }
}
#[test]
fn a_private_message_gives_a_notice_its_conversation_and_nothing_else() {
    let mut message = social::Message {
        decrypted: true,
        id: "m".into(),
        channel_id: "dm".into(),
        author: Default::default(),
        content: "Tajne".into(),
        created_at: String::new(),
        encrypted: Some(Default::default()),
        system: None,
        attachments: vec![],
    };
    message.author.id = "maja".into();
    assert_eq!(conversation(&message, "leon").as_deref(), Some("dm"));
    // One's own from another device, and a line about the conversation.
    assert_eq!(conversation(&message, "maja"), None);
    message.system = Some(Default::default());
    assert_eq!(conversation(&message, "leon"), None);
}
#[test]
fn the_settings_hear_what_the_system_can_show() {
    let mut n = Notices::default();
    assert_eq!(n.popups(), Popups::Unknown);
    let (sender, rx) = mpsc::sync_channel(1);
    n.probe = Some(rx);
    assert_eq!(n.popups(), Popups::Unknown);
    sender.send(Popups::Ready).unwrap();
    assert_eq!(n.popups(), Popups::Ready);
    assert!(n.probe.is_none());
    // A later answer replaces it, as the system's setting may change.
    let (sender, rx) = mpsc::sync_channel(1);
    n.probe = Some(rx);
    sender.send(Popups::Blocked).unwrap();
    assert_eq!(n.popups(), Popups::Blocked);
}
