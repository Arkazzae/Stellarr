use crate::drafts::{Mirror, Rooms};
use crate::input::Hears;
use crate::notices::Place;
use crate::{Cause, both};
use std::env;
use std::time::{Duration, Instant};
use stellarr_client::awake::Need;
use stellarr_client::chat_ops::appearance::{Theme, better_discord::Ask};
use stellarr_client::images::{Frame, PhotoResult};
use stellarr_client::live::{Page, Read, Target};
use stellarr_client::tr;
use stellarr_client::{
    Access, Client, Command, Compose, Credentials, Event as Update, HEART, Member, new_message_id,
    trust,
};
use stellarr_demo::accessibility::{Item, Snapshot};
use stellarr_demo::language::worker_message;
use stellarr_demo::{
    Action, Advance, ChatScene, Cursor, DeviceTheme, Event, Follow, Invite, Login, LoginAction,
    SecurityTold, Windows,
};
use stellarr_ui::{motion::Reduce, paint::Surface};
use winit::event_loop::EventLoopProxy;

/// The language the account screens start in, before any window opens:
/// `STELLARR_LANG`, the language last picked in the app, the system's, then
/// English.
pub fn choose_locale() {
    use stellarr_client::language;
    let forced = env::var("STELLARR_LANG").ok();
    let locale = language::choose(
        forced.as_deref(),
        language::remembered(),
        language::system(),
    );
    stellarr_demo::language::sign_in(locale);
}

/// The theme this device showed last, whoever was signed in.
fn last_theme() -> Theme {
    use stellarr_client::chat_ops::appearance::kept;
    let last = kept::location().and_then(|path| kept::last(&path));
    last.map(|(_, theme)| theme).unwrap_or_default()
}

/// Whether the app starts light, on a system that is light or is not.
pub fn starts_light(system: bool) -> bool {
    let mut theme = DeviceTheme::new(last_theme());
    theme.scheme(system);
    theme.pale_frame()
}

/// Leaving a channel marks it read, as the web does, whether or not its
/// messages have come yet. Arriving does not: that would erase the unread
/// line before the reader saw it. The count goes with the channel, so the
/// rail never shows what was just read.
fn leave(
    client: &Client,
    ids: &[String],
    latest: &[Option<String>],
    read: &mut [Option<String>],
    unread: &mut [u32],
    i: usize,
) {
    let Some(id) = ids.get(i) else {
        return;
    };
    if latest[i].is_some() && latest[i] == read[i] {
        return;
    }
    if client.command(Command::Read(id.clone())) {
        read[i].clone_from(&latest[i]);
        unread[i] = 0;
    }
}

/// The windows an update can change before it is taken in. The stage's
/// own window paints the call: its people with their names and avatars,
/// its bar and the palette, so an update reaching any of those, or one
/// not looked into, draws both windows. What only the rooms, their
/// messages and the rail show draws the main window alone.
fn reach(update: &Update) -> Option<Cause> {
    use stellarr_client::voice::Update as Call;
    Some(match update {
        Update::Voice(Call::Picture(..) | Call::Preview(..) | Call::SharePreview(..)) => {
            Cause::Pictures
        }
        // The counts sent with it carry what a read changes, and a saved
        // theme has been on screen since it was chosen.
        Update::Read(_) | Update::Appearance(_) => return None,
        // It is told outside the windows, if at all.
        Update::Entry(_) | Update::Badge(_) => return None,
        // The theme colours every window.
        Update::Bootstrap { .. } => Cause::Input,
        Update::Chat(_, stellarr_client::chat_ops::ResultView::Theme(_)) => Cause::Input,
        Update::Snapshot { .. }
        | Update::RosterBots(_)
        | Update::Unread(..)
        | Update::Typing(_)
        | Update::Sent(_)
        | Update::SendFailed(..)
        | Update::Lookup(..)
        | Update::ThreadMetadata(..)
        | Update::Threads(..)
        | Update::ThreadChanged(..)
        | Update::Scheduled(_)
        | Update::Heard(_)
        | Update::Post(_)
        | Update::Gif(_)
        | Update::ServerAge(_)
        | Update::Presence(..)
        | Update::Running(_)
        | Update::RunningChanged(..)
        | Update::Direct(_)
        | Update::Still(..)
        | Update::Wave(..)
        | Update::Saving(..)
        | Update::Translation(_)
        | Update::Error(_) => Cause::Room,
        Update::Voice(_)
        | Update::Alerts(_)
        | Update::Account(_)
        | Update::Changed(_)
        | Update::Refreshed(_)
        | Update::Language(..)
        | Update::Recovery(_)
        | Update::Founding
        | Update::Founded(_)
        | Update::Enrollment(_)
        | Update::EnrollmentCancelled
        | Update::PasswordProof(_)
        | Update::ProviderProof(_)
        | Update::ReducedMotion(_)
        | Update::DeveloperMode(_)
        | Update::Wallpaper(_)
        | Update::Photo(..)
        | Update::Social(_)
        | Update::EmojiImages(_)
        | Update::Image(..)
        | Update::Face(..)
        | Update::Wants(..)
        | Update::Browser(_)
        | Update::Challenge(_)
        | Update::ChallengeWithKey(_)
        | Update::TrustedDevice { .. }
        | Update::Asked(_)
        | Update::MailCode { .. }
        | Update::ChallengeMessage(_)
        | Update::Chat(..)
        | Update::ChannelLayout { .. }
        | Update::Withheld(_)
        | Update::ServerUpdated(_)
        | Update::Servers(_)
        | Update::SwitchFailed
        | Update::Profile(_)
        | Update::CustomStatus(_)
        | Update::Removed(_)
        | Update::Status(_)
        | Update::Ended(_)
        | Update::Stopped(_)
        | Update::Certificate(_) => Cause::Update,
    })
}

/// Where a notice's place is seen from this window: `Some(None)` is the
/// conversation that rings, None a place that is not there any more.
fn destination(
    place: &Place,
    servers: &[String],
    open: usize,
    channels: &[String],
    ringing: Option<&str>,
) -> Option<Option<Follow>> {
    let server = |id: &String| servers.iter().position(|s| s == id);
    let find = |id: &String| channels.iter().position(|c| c == id);
    Some(Some(match place {
        Place::Call(id) => return (ringing == Some(id)).then_some(None),
        Place::Direct(id) => Follow::Direct(id.clone()),
        Place::Channel { server: s, id } => match server(s)? {
            i if i == open => Follow::Channel(find(id)?),
            i => Follow::Server(i),
        },
        Place::Event { server: s, id } => match server(s)? {
            i if i == open => Follow::Event(id.clone()),
            i => Follow::Server(i),
        },
    }))
}

/// Counts for the rail. The channel on screen shows none, as on the web: it
/// is marked read when it is left.
fn shown(unread: &[u32], open: usize) -> Vec<u32> {
    let mut counts = unread.to_vec();
    if let Some(n) = counts.get_mut(open) {
        *n = 0;
    }
    counts
}

/// What a window measures until it has its own size.
pub const SIZE: (u32, u32) = (1280, 800);

/// The sample chat.
pub fn sample(w: u32, h: u32) -> ChatScene {
    ChatScene::new(w, h, 10_000)
}

/// A channel's message as the scene takes it.
pub fn row<'a>(
    m: &'a std::sync::Arc<stellarr_client::Message>,
    me: &str,
) -> stellarr_demo::Message<'a> {
    let like = m.reactions.iter().find(|r| r.emoji == HEART);
    stellarr_demo::Message {
        raw: Some(m),
        author_id: &m.author.id,
        own: m.author.id == me,
        likes: like.map_or(0, |r| r.count),
        liked: like.is_some_and(|r| r.mine),
        reply: m.reply_to.as_ref().map(|q| q.preview.as_str()),
        id: &m.id,
        name: &m.author.display_name,
        created_at: &m.created_at,
        content: &m.content,
        edited: m.edited_at.is_some(),
    }
}

/// The room an answer belongs to: the one that asked, when it is still
/// there. An activity's answer names its own place, so it arrives even when
/// the room it was asked from is gone.
fn asker(
    ids: &[String],
    room: &str,
    result: &stellarr_client::chat_ops::ResultView,
) -> Option<usize> {
    use stellarr_client::chat_ops::ResultView;
    let anywhere = ids.is_empty() && room.is_empty() || matches!(result, ResultView::Activity(_));
    ids.iter()
        .position(|id| id == room)
        .or_else(|| anywhere.then_some(0))
}

/// The whole address of `url`, which is one already or a path on the server.
fn absolute(origin: &str, url: String) -> String {
    if url.starts_with('/') {
        format!("{}{url}", origin.trim_end_matches('/'))
    } else {
        url
    }
}

/// A made server's name and description by its ID.
type Made = (String, String, String);

/// The made server whose invite screen waits for a switch to land on it: the
/// one the create dialog has just made, or one a refused switch kept, while
/// the switch goes to it. The web keeps the made server's ID the same way and
/// forgets it once the session comes back anywhere else.
fn created_for(
    made: Option<(usize, String, String)>,
    kept: Option<Made>,
    servers: &[String],
    i: usize,
) -> Option<Made> {
    let id = servers.get(i)?;
    made.filter(|(at, ..)| *at == i)
        .map(|(_, name, about)| (id.clone(), name, about))
        .or(kept)
        .filter(|(kept, ..)| kept == id)
}

/// The made server's name and description once the session lands on it. A
/// session that comes back on the server it was on, after a reconnect or a
/// new layout, leaves it waiting.
fn landed(created: &mut Option<Made>, server: &str) -> Option<(String, String)> {
    if created.as_ref().is_some_and(|(id, ..)| id == server) {
        created.take().map(|(_, name, about)| (name, about))
    } else {
        None
    }
}

/// Sends the older page the transcript asked for, or tells it the queue is full.
fn older_page(chat: &mut ChatScene, client: Option<&Client>, ids: &[String]) {
    if let Some((i, token)) = chat.next_history_page()
        && !client.is_some_and(|client| {
            ids.get(i)
                .is_some_and(|id| client.command(Command::Lookup(id.clone(), token, None)))
        })
    {
        chat.lookup_result(
            i,
            token,
            stellarr_client::chat_ops::ResultView::Error(busy()),
        );
    }
}

fn busy() -> &'static str {
    tr!(
        "Kolejka jest pełna. Spróbuj ponownie.",
        "Queue full. Try again.",
        "Warteschlange voll. Erneut versuchen."
    )
}
/// Puts words on the clipboard. The app keeps it open, as on X11 what was
/// copied is only there while its owner is.
fn clip(clipboard: &mut Option<arboard::Clipboard>, words: &str) -> bool {
    if clipboard.is_none() {
        *clipboard = arboard::Clipboard::new().ok()
    }
    clipboard
        .as_mut()
        .is_some_and(|c| c.set_text(words).is_ok())
}
/// Writes the recovery codes the person chose to save, readable by them alone
/// where the system allows it.
fn save_private(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)?.write_all(text.as_bytes())
}
/// Asks where the recovery codes go and writes them there: whether it
/// worked. A closed dialog saves nothing and says nothing.
fn save_codes(name: &str, text: &stellarr_client::social::Secret) -> Option<bool> {
    let path = rfd::FileDialog::new()
        .set_file_name(name)
        .add_filter(tr!("Tekst", "Text", "Text"), &["txt"])
        .save_file()?;
    Some(save_private(&path, text.reveal()).is_ok())
}
/// Says where each notice's channel and server stand in the reader's lists,
/// so a row can open them, and which scheduled messages go to another
/// server than `here`, the one on screen, or to which of its channels.
fn place_rows(
    view: &mut stellarr_client::chat_ops::agenda::View,
    ids: &[String],
    servers: &[String],
    here: Option<&String>,
) {
    use stellarr_client::chat_ops::agenda::View;
    if let View::AccountQueue(rows) = view {
        for row in rows {
            place_scheduled(row, ids, here);
        }
        return;
    }
    let notices = match view {
        View::Notification(n) => std::slice::from_mut(&mut **n),
        View::Inbox(page) => &mut page.items[..],
        _ => &mut [],
    };
    for n in notices {
        let Some(t) = n.target.as_deref_mut() else {
            continue;
        };
        n.channel_index = t
            .channel_id
            .as_ref()
            .and_then(|id| ids.iter().position(|k| k == id));
        t.server_index = t
            .server_id
            .as_ref()
            .and_then(|id| servers.iter().position(|k| k == id));
    }
}
/// Whether a scheduled message goes to another server than `here`, and
/// where its channel stands in the reader's list when it does not.
fn place_scheduled(
    row: &mut stellarr_client::chat_ops::agenda::Scheduled,
    ids: &[String],
    here: Option<&String>,
) {
    let t = &mut row.target;
    t.elsewhere = t.server_id.is_some() && t.server_id.as_ref() != here;
    t.channel_index = (t.channel_id.as_ref())
        .filter(|_| !t.elsewhere)
        .and_then(|id| ids.iter().position(|k| k == id));
}
/// How long the address of an invite may take to answer whether it is a
/// Stellarr instance, before the browser opens it like any other link.
const PATIENCE: Duration = Duration::from_secs(4);

/// An invite to another address, and the client that asks there.
struct Asked {
    invite: Invite,
    client: Option<Client>,
    at: Instant,
}
struct Attempt {
    id: String,
    content: String,
    mode: Compose,
    /// The composer's uploaded files that go with it.
    files: Vec<String>,
    pending: bool,
}

pub struct Session {
    notices: crate::notices::Notices,
    icon: crate::notices::Icon,
    /// Whether a finger is the main pointer.
    coarse: bool,
    /// The theme this device keeps, for what shows without a signed-in app.
    theme: DeviceTheme,
    login: Option<Login>,
    chat: Option<ChatScene>,
    client: Option<Client>,
    ids: Vec<String>,
    attempts: Vec<Option<Attempt>>,
    wake: EventLoopProxy<crate::Wake>,
    w: u32,
    h: u32,
    signing_out: bool,
    switching: bool,
    live: bool,
    /// The server the last worker was started for.
    origin: String,
    me: String,
    members: Vec<Member>,
    servers: Vec<String>,
    /// An event to open once the switch to its server lands: server id, event id.
    open_after: Option<(String, String)>,
    /// A notice's place on another server, once the switch to it lands.
    follow_after: Option<Place>,
    /// The last invite pressed, until its address answers.
    asked: Option<Asked>,
    /// A server the create dialog just made: its ID, name and description.
    /// The dialog comes back on it with its invite screen once it opens,
    /// after a refused switch too, until a switch goes elsewhere.
    created_after: Option<Made>,
    unread: Vec<u32>,
    // Last rendered message id vs last submitted receipt, per channel.
    latest: Vec<Option<String>>,
    read: Vec<Option<String>>,
    // The channel on screen, which is marked read when it is left.
    open: usize,
    clipboard: Option<arboard::Clipboard>,
    /// Updates the benchmark queued, read before the worker's.
    #[cfg(feature = "stage-bench")]
    bench: std::collections::VecDeque<Update>,
    drafts: Mirror,
    updates: crate::updates::Running,
}

impl Session {
    pub fn snapshot(&self, scale: f64, visible: bool) -> Snapshot {
        if !visible || self.signing_out {
            return Snapshot::new(scale, None, None);
        }
        if self.switching {
            return Snapshot::opening(scale, self.w, self.h);
        }
        Snapshot::new(scale, self.login.as_ref(), self.chat.as_ref())
    }

    pub fn focus_item(&mut self, item: &Item) -> bool {
        item.focus(self.login.as_mut(), self.chat.as_mut())
    }

    pub fn shortcut_scene(&mut self) -> Option<&mut ChatScene> {
        if self.login.is_some() || self.signing_out {
            return None;
        }
        self.chat.as_mut()
    }

    /// Who the main window's keys are for: the app, or the call behind an
    /// invite's page and then the page.
    pub fn hears(&mut self) -> Option<Hears<'_>> {
        let Some(login) = self.login.as_ref().filter(|login| login.over_app()) else {
            return self.shortcut_scene().map(Hears::App);
        };
        let typing = login.typing();
        let call = self.chat.as_ref()?.voice.as_ref()?;
        Some(Hears::Page {
            keys: &call.keys,
            talks: call.current.is_some() && call.push_to_talk(),
            typing,
        })
    }

    /// Whether Shift is held, with which a press goes on from what is selected
    /// in whatever shows.
    pub fn hold_shift(&mut self, held: bool) {
        match (&mut self.login, &mut self.chat) {
            (Some(login), _) => login.hold_shift(held),
            (None, Some(chat)) => chat.hold_shift(held),
            _ => {}
        }
    }

    /// The scene of the call, also while an account screen lies over it.
    pub fn any_call(&mut self) -> Option<&mut ChatScene> {
        self.chat.as_mut()
    }

    /// What has to stay on, given whether the main window and the stage's own
    /// one show.
    pub fn awake(&self, main: bool, popout: bool) -> Need {
        let chat = self.chat.as_ref().filter(|_| !self.signing_out);
        let need = chat.map(|chat| chat.awake(main, popout));
        let need = need.unwrap_or_default();
        // A call goes on under the account screens, without its pictures.
        Need {
            display: need.display && self.login.is_none(),
            ..need
        }
    }
    /// Whether a page is open that may play a video.
    pub fn pages_open(&self) -> bool {
        self.chat.as_ref().is_some_and(ChatScene::pages_open)
    }
    /// Whether anything in a message plays aloud.
    pub fn heard(&self) -> bool {
        self.chat.as_ref().is_some_and(ChatScene::clip_heard)
    }

    /// The windows the call wants besides the main one: none while the
    /// account screens show.
    pub fn windows(&mut self) -> Windows {
        self.shortcut_scene()
            .map(ChatScene::windows)
            .unwrap_or_default()
    }
    /// What readers find in the stage's window.
    pub fn popout_snapshot(&mut self, scale: f64, visible: bool) -> Snapshot {
        match self.shortcut_scene() {
            Some(chat) if visible => chat.popout_snapshot(scale),
            _ => Snapshot::new(scale, None, None),
        }
    }
    pub fn popout_focus_item(&mut self, item: &Item) -> bool {
        self.shortcut_scene()
            .is_some_and(|chat| chat.popout_focus_item(item))
    }
    /// An input in the stage's window. Its member menu can ask for the same
    /// requests the main window's do.
    pub fn popout_event(&mut self, event: Event, now: u64) -> bool {
        if self.signing_out || self.switching {
            return false;
        }
        let Some(chat) = self.shortcut_scene() else {
            return false;
        };
        let redraw = chat.popout_event(event, now);
        self.perform(now, redraw)
    }
    /// A detached channel call for the stage benchmark: the stage in the
    /// main window, in its own (`out`), or with its screen pinned (`pin`).
    #[cfg(feature = "stage-bench")]
    pub fn stage_bench(&mut self, out: bool, pin: bool) {
        self.login = None;
        self.chat = Some(ChatScene::call_fixture(self.w, self.h, 8, out, pin));
        // Its channels are known as a server's are, so that a busy server's
        // updates find them, and the rail lists them so.
        let channels = 4;
        self.ids = (0..channels).map(|i| format!("bench-{i}")).collect();
        if let Some(chat) = &mut self.chat {
            use stellarr_client::chat_ops::admin::{Room, order::Layout};
            let room = |id: &String| Room {
                section_id: None,
                id: id.clone(),
                name: id.clone(),
                topic: String::new(),
                user_limit: 0,
                kind: "text".into(),
            };
            let layout = Layout {
                rooms: self.ids.iter().map(room).collect(),
                sections: vec![],
            };
            chat.navigation(std::sync::Arc::new(layout), &self.ids);
        }
        self.unread = vec![0; channels];
        self.latest = vec![None; channels];
        self.read = vec![None; channels];
        self.attempts = (0..channels).map(|_| None).collect();
    }
    /// Queues the `n`th update of a busy server as its worker sends them
    /// during a call: a message in another channel, the count of a second
    /// one that leaves it as it was, that channel read elsewhere, and a
    /// person's presence.
    #[cfg(feature = "stage-bench")]
    pub fn bench_update(&mut self, n: u64) {
        let other = self.ids.get(1).cloned().unwrap_or_default();
        let count = (n / 4 % 9 + 1) as u32;
        let presence = if (n / 4).is_multiple_of(2) {
            "idle"
        } else {
            "online"
        };
        self.bench.push_back(match n % 4 {
            0 | 1 => Update::Unread(other, count),
            2 => Update::Read(other),
            _ => Update::Presence("bench-person".into(), presence.into()),
        });
    }
    /// New frames for every picture of the benchmark's call.
    #[cfg(feature = "stage-bench")]
    pub fn stage_pictures(&mut self, n: u64) {
        if let Some(chat) = &mut self.chat {
            chat.fixture_pictures(n)
        }
    }

    /// `sample` is the chat to start in, for the runs without a server.
    pub fn new(wake: EventLoopProxy<crate::Wake>, sample: Option<ChatScene>, smoke: bool) -> Self {
        let (w, h) = SIZE;
        let mut session = Self {
            w,
            h,
            notices: Default::default(),
            icon: Default::default(),
            coarse: false,
            theme: DeviceTheme::new(last_theme()),
            wake,
            login: sample.is_none().then(|| {
                if smoke {
                    Login::new(w, h, String::new())
                } else {
                    Self::form(w, h)
                }
            }),
            chat: sample,
            client: None,
            ids: Vec::new(),
            attempts: Vec::new(),
            signing_out: false,
            switching: false,
            live: false,
            origin: String::new(),
            me: String::new(),
            members: vec![],
            servers: vec![],
            open_after: None,
            follow_after: None,
            asked: None,
            created_after: None,
            unread: vec![],
            latest: vec![],
            read: vec![],
            open: 0,
            clipboard: None,
            #[cfg(feature = "stage-bench")]
            bench: Default::default(),
            drafts: Mirror::default(),
            updates: Default::default(),
        };
        session.start_form();
        session
    }
    /// Puts the sample chat in the window. Only the scripted runs call it:
    /// a person has no way to it.
    pub fn open_sample(&mut self) {
        self.login = None;
        self.chat = Some(sample(self.w, self.h));
    }
    /// Signs in with the session kept for the address given by STELLARR_URL,
    /// or else the instance last signed in to, or asks it what it offers, as
    /// the first page does with a typed one.
    fn start_form(&mut self) {
        let action = self.login.as_mut().and_then(Login::start);
        self.login_action(action);
    }
    fn form(w: u32, h: u32) -> Login {
        stellarr_demo::language::reset();
        let origin = env::var("STELLARR_URL")
            .ok()
            .filter(|url| !url.trim().is_empty())
            .or_else(stellarr_client::last_instance)
            .unwrap_or_default();
        Login::new(w, h, origin)
    }
    pub fn resize(&mut self, w: u32, h: u32) {
        (self.w, self.h) = (w, h);
        if let Some(login) = &mut self.login {
            login.resize(w, h)
        }
        if let Some(chat) = &mut self.chat {
            chat.resize(w, h)
        }
    }
    /// Send one step of a security change to the worker.
    fn ceremony(client: &Client, step: stellarr_demo::Ceremony) -> bool {
        use stellarr_client::Enroll;
        use stellarr_demo::Ceremony;
        let named = |name: Option<String>| name.map(|n| Command::Enroll(Enroll::Name(n)));
        let commands: Vec<Command> = match step {
            Ceremony::Start { email } => vec![Command::Enroll(Enroll::Start { email })],
            Ceremony::Passkey(name) => named(name)
                .into_iter()
                .chain([Command::Enroll(Enroll::Passkey)])
                .collect(),
            Ceremony::Key(pin) => vec![Command::Enroll(Enroll::UseKey(pin))],
            Ceremony::Verify(index, code, name) => named(name)
                .into_iter()
                .chain([Command::Verify(index, code.reveal().to_owned())])
                .collect(),
            Ceremony::SendEmail(index) => vec![Command::SendEmail(index)],
            Ceremony::Password(given) => vec![Command::Enroll(Enroll::Password(given))],
            Ceremony::Provider(index) => vec![Command::Enroll(Enroll::Provider(index))],
            Ceremony::Remember(on) => vec![Command::Enroll(Enroll::Remember(on))],
            Ceremony::Acknowledge => vec![Command::Enroll(Enroll::Acknowledge)],
            Ceremony::Cancel => vec![Command::Enroll(Enroll::Cancel)],
        };
        commands.into_iter().all(|command| client.command(command))
    }
    /// A change made in the security settings waits for the worker.
    fn changing_security(&self) -> bool {
        self.chat.as_ref().is_some_and(|c| c.security_waiting())
    }
    /// Says how far that change is. What its dialog answers at once goes
    /// back to the worker.
    fn tell_security(&mut self, told: SecurityTold) {
        let Some(chat) = self.chat.as_mut().filter(|c| c.security_waiting()) else {
            return;
        };
        if let Some(step) = chat.security_told(told)
            && !(self.client.as_ref()).is_some_and(|c| Self::ceremony(c, step))
        {
            chat.chat_result(0, stellarr_client::chat_ops::ResultView::Error(busy()));
        }
    }
    /// Looks for new versions of the app from now on.
    pub fn follow_updates(&mut self, updates: std::sync::Arc<stellarr_updater::Updates>) {
        self.updates = crate::updates::Running::start(updates, self.wake.clone())
    }
    /// The main window has drawn.
    pub fn first_frame(&self) {
        self.updates.shown()
    }
    /// The worker has news of a new version.
    pub fn updates_changed(&mut self) {
        // One that was installed waits for the person's word when a restart
        // would cut something off.
        if self.updates.follow() && !self.chat.as_ref().is_some_and(ChatScene::restart_cuts) {
            self.updates.press(stellarr_demo::UpdatePress::Restart)
        }
    }
    /// Nothing is downloaded while the person talks.
    pub fn hold_updates(&self) {
        let voice = self.chat.as_ref().and_then(|chat| chat.voice.as_ref());
        self.updates
            .hold(voice.is_some_and(|voice| voice.current.is_some()))
    }
    /// How much motion the windows go without: all of it by the account's
    /// own setting, or, where the system asks for less, what the web's
    /// rules say. An entry screen may be a new one, so it hears of the
    /// pointer, of the updates and of the call behind it here too.
    pub fn reduced_motion(&mut self, system: bool) -> Reduce {
        if let Some(login) = &mut self.login {
            login.pointer_coarse(self.coarse);
            login.set_calm(system);
            login.update_status(self.updates.status());
            login.call_behind_is(self.chat.as_ref().and_then(ChatScene::invite_call));
        }
        if let Some(chat) = &mut self.chat {
            chat.update_status(self.updates.status());
            chat.set_system_motion(system);
            if chat.reduced_motion() {
                return Reduce::Setting;
            }
        }
        if system { Reduce::System } else { Reduce::Off }
    }
    pub fn next_frame(&self) -> Option<u64> {
        if self.login.is_some() || self.switching || self.signing_out {
            return None;
        }
        let chat = self.chat.as_ref()?;
        chat.next_frame()
            .into_iter()
            .chain(chat.import_deadline())
            .chain(chat.search_deadline())
            .chain(chat.security_deadline())
            .chain(chat.encryption_deadline())
            .chain(chat.theme_deadline())
            .min()
    }
    /// [ChatScene::recheck], and when to ask next.
    pub fn recheck(&mut self, now: u64) -> (bool, Option<u64>) {
        match &mut self.chat {
            Some(chat) if self.login.is_none() && !self.switching && !self.signing_out => {
                (chat.recheck(now), chat.next_check())
            }
            _ => (false, None),
        }
    }
    /// Saves the theme once the person paused after changing it, or what
    /// still waits right now.
    fn save_theme(&mut self, now: u64, at_once: bool) {
        if let (Some(chat), Some(client)) = (&mut self.chat, &self.client) {
            let change = if at_once {
                chat.flush_theme()
            } else {
                chat.poll_theme(now)
            };
            if let Some(change) = change
                && !client.command(Command::Appearance(Box::new(change)))
            {
                chat.theme_not_sent()
            }
        }
    }
    /// The main window is covered or minimized and draws no more, so the
    /// wait for the next change would not end.
    pub fn hidden(&mut self, now: u64) {
        if !self.switching && !self.signing_out {
            self.save_theme(now, true)
        }
    }
    pub fn advance(&mut self, now: u64) -> Advance {
        if !self.switching && !self.signing_out && self.login.is_none() {
            self.save_theme(now, false)
        }
        if !self.switching
            && !self.signing_out
            && self.login.is_none()
            && let (Some(chat), Some(client)) = (&mut self.chat, &self.client)
            && let Some((i, op)) = chat.poll_import(now).or_else(|| chat.poll_activity(now))
        {
            let refused = op.refused(busy());
            let room = self.ids.get(i).cloned().unwrap_or_default();
            if !client.command(Command::Chat(room, op)) {
                chat.chat_result(i, refused);
            }
        }
        // The channel panel's search waits for typing to pause, as on the web.
        if !self.switching
            && !self.signing_out
            && self.login.is_none()
            && let (Some(chat), Some(client)) = (&mut self.chat, &self.client)
            && let Some((i, token, op)) = chat.poll_search(now)
            && !self
                .ids
                .get(i)
                .is_some_and(|id| client.command(Command::Lookup(id.clone(), token, Some(op))))
        {
            chat.lookup_result(
                i,
                token,
                stellarr_client::chat_ops::ResultView::Error(busy()),
            );
        }
        // The open security pane loads its lists and polls sessions.
        if !self.switching
            && !self.signing_out
            && self.login.is_none()
            && let (Some(chat), Some(client)) = (&mut self.chat, &self.client)
            && let Some((i, op)) = chat.poll_security(now)
            && !client.command(Command::Chat(
                self.ids.get(i).cloned().unwrap_or_default(),
                op,
            ))
        {
            chat.chat_result(i, stellarr_client::chat_ops::ResultView::Error(busy()));
        }
        // The settings ask where the account's keys stand as they open.
        if !self.switching
            && !self.signing_out
            && self.login.is_none()
            && let (Some(chat), Some(client)) = (&mut self.chat, &self.client)
            && let Some(op) = chat.poll_encryption()
            && !client.command(Command::Social(op))
        {
            chat.social_result(stellarr_client::social::View::Encryption(
                stellarr_client::encryption::Report::Error(busy()),
            ));
        }
        let mut did = (self.chat.as_mut()).map_or_else(Advance::default, |c| c.advance(now));
        did.moving |= self.login.as_mut().is_some_and(Login::drag_on);
        did
    }
    pub fn cursor(&self) -> Cursor {
        if self.switching || self.signing_out {
            return Cursor::Default;
        }
        self.login
            .as_ref()
            .map(Login::cursor)
            .or_else(|| self.chat.as_ref().map(ChatScene::cursor))
            .unwrap_or(Cursor::Default)
    }
    pub fn ime_position(&self) -> Option<(i32, i32)> {
        if let Some(login) = &self.login {
            login.ime_position()
        } else {
            self.chat.as_ref()?.ime_position()
        }
    }
    pub fn scheme(&mut self, light: bool) {
        self.theme.scheme(light);
        if let Some(chat) = &mut self.chat {
            chat.system_scheme(light);
        }
    }
    /// Whether a finger is the computer's main pointer. True when that
    /// changes what is shown.
    pub fn coarse(&mut self, coarse: bool) -> bool {
        self.coarse = coarse;
        let login = (self.login.as_mut()).is_some_and(|login| login.pointer_coarse(coarse));
        (self.chat.as_mut()).is_some_and(|chat| chat.pointer_coarse(coarse)) || login
    }
    /// The display scale, for what renders in physical pixels.
    pub fn rescale(&mut self, scale: f64) {
        if let Some(chat) = &mut self.chat {
            chat.rescale(scale as f32)
        }
    }
    pub fn draw(&self, s: &mut Surface) {
        if self.switching {
            self.theme.outline(s, self.w, self.h)
        } else if let Some(login) = &self.login {
            login.draw(s, &self.theme)
        } else if let Some(chat) = &self.chat {
            chat.draw(s)
        }
    }

    /// Whether a light frame goes with that.
    pub fn pale_frame(&self) -> bool {
        match &self.chat {
            Some(chat) if !self.switching && self.login.is_none() => chat.pale_frame(),
            _ => self.theme.pale_frame(),
        }
    }

    /// Whether a finger that held still where the pointer is, in the main
    /// window or in the stage's own, is over words a press takes.
    pub fn word_under(&mut self, popout: bool, now: u64) -> bool {
        if self.signing_out || self.switching {
            return false;
        }
        match (&mut self.login, &mut self.chat) {
            (Some(login), _) => !popout && login.word_under(),
            (None, Some(chat)) if popout => {
                let word = chat.with_popout(|chat| chat.word_under(now));
                word.unwrap_or(false)
            }
            (None, Some(chat)) => chat.word_under(now),
            _ => false,
        }
    }
    /// Opens the menu for what the finger took there.
    pub fn offer_picked(&mut self, popout: bool) {
        match (&mut self.login, &mut self.chat) {
            (Some(login), _) => login.offer_picked(),
            (None, Some(chat)) if popout => {
                chat.with_popout(ChatScene::offer_picked);
            }
            (None, Some(chat)) => chat.offer_picked(),
            _ => {}
        }
    }
    /// Whether a field's menu asked for what the clipboard holds.
    pub fn takes_paste(&mut self) -> bool {
        match (&mut self.login, &mut self.chat) {
            (Some(login), _) => login.takes_paste(),
            (None, Some(chat)) => chat.takes_paste(),
            _ => false,
        }
    }

    /// Carries out what the account screens asked for.
    fn login_action(&mut self, action: Option<LoginAction>) {
        // An invite leads on from the app that was open, which stays signed
        // in on this device.
        if matches!(action, Some(LoginAction::Connect { .. }))
            && self.login.as_mut().is_some_and(Login::leave_app)
        {
            self.drop_session()
        }
        if let Some(login) = &mut self.login {
            match action {
                Some(LoginAction::Enroll(action)) => {
                    if !self
                        .client
                        .as_ref()
                        .is_some_and(|c| c.command(Command::Enroll(action)))
                    {
                        login.challenge_message(busy())
                    }
                }
                Some(LoginAction::Cancel) if self.chat.is_some() => {
                    if self.client.as_ref().is_some_and(|c| {
                        c.command(Command::Enroll(stellarr_client::Enroll::Cancel))
                    }) {
                        self.login = None;
                    }
                }
                Some(LoginAction::Cancel) => self.client = None,
                Some(LoginAction::Back(_)) if login.over_app() => {
                    if self.chat.is_some() {
                        stellarr_client::language::activate(login.app_language());
                    }
                    self.login = login.in_place_of_app()
                }
                Some(LoginAction::Call(ask)) => {
                    if let Some(chat) = &mut self.chat {
                        chat.invite_call_asked(ask)
                    }
                }
                Some(LoginAction::Back(origin)) => {
                    self.client = None;
                    self.login = Some(Login::new(self.w, self.h, origin));
                    self.start_form();
                }
                Some(LoginAction::Verify(index, code)) => {
                    if !self
                        .client
                        .as_ref()
                        .is_some_and(|c| c.command(Command::Verify(index, code)))
                    {
                        login.challenge_message(busy());
                    }
                }
                Some(LoginAction::SendEmail(index)) => {
                    if !self
                        .client
                        .as_ref()
                        .is_some_and(|c| c.command(Command::SendEmail(index)))
                    {
                        login.challenge_message(busy());
                    }
                }
                Some(LoginAction::Open(url)) => {
                    if open::that_detached(url).is_err() {
                        login.error(tr!(
                            "Nie udało się otworzyć przeglądarki.",
                            "Could not open browser.",
                            "Browser konnte nicht geöffnet werden."
                        ))
                    }
                }
                Some(LoginAction::Connect {
                    access,
                    origin,
                    username,
                    password,
                }) => {
                    self.origin.clone_from(&origin);
                    let credentials = Credentials {
                        origin,
                        username,
                        password,
                        server_id: env::var("STELLARR_SERVER_ID")
                            .ok()
                            .filter(|s| !s.is_empty()),
                        cache_dir: env::var_os("STELLARR_CACHE_DIR")
                            .filter(|s| !s.is_empty())
                            .map(Into::into),
                    };
                    let wake = self.wake.clone();
                    let keep = login.keep_signed_in();
                    if self.chat.is_none() {
                        self.drafts = Mirror::fresh();
                    }
                    match Client::connect_kept(credentials, access, keep, move || {
                        let _ = wake.send_event(crate::Wake::Client);
                    }) {
                        Ok(client) => self.client = Some(client),
                        Err(error) => login.error(worker_message(error)),
                    }
                }
                Some(LoginAction::Copy(text)) => {
                    login.copied(clip(&mut self.clipboard, text.reveal()));
                }
                Some(LoginAction::Clip(text)) => {
                    // The page's own copy button says "copied" for itself only.
                    if !clip(&mut self.clipboard, text.reveal()) {
                        login.copied(false);
                    }
                }
                Some(LoginAction::Download { name, text }) => {
                    if let Some(done) = save_codes(&name, &text) {
                        login.downloaded(done);
                    }
                }
                Some(action @ (LoginAction::Reload | LoginAction::Logout)) => {
                    let command = if matches!(action, LoginAction::Reload) {
                        Command::Reload
                    } else {
                        Command::Logout
                    };
                    if !self.client.as_ref().is_some_and(|c| c.command(command)) {
                        self.end(busy())
                    }
                }
                Some(LoginAction::Language(locale)) => stellarr_client::language::remember(locale),
                Some(LoginAction::Update(press)) => self.updates.press(press),
                Some(LoginAction::Trust(refusal)) => match trust::trust(&refusal) {
                    Ok(()) => {
                        // Not which one: its mark names the server.
                        crate::journal::note(match &refusal.pinned {
                            Some(_) => "the server's new certificate was trusted",
                            None => "the server's certificate was trusted",
                        });
                        let next = login.trusted();
                        self.login_action(next);
                    }
                    Err(error) => login.error(worker_message(error)),
                },
                None => {}
            }
        }
    }

    pub fn event(&mut self, event: Event, now: u64) -> bool {
        if self.signing_out || self.switching {
            return false;
        }
        if let Some(login) = &mut self.login {
            if let Some(chat) = &mut self.chat
                && chat.invite_call_key(&event)
            {
                return true;
            }
            let action = login.event(event);
            self.login_action(action);
            return true;
        }
        let Some(chat) = &mut self.chat else {
            return false;
        };
        let redraw = chat.event(event, now);
        if let Some(i) = chat.take_typing()
            && self.live
            && let Some(id) = self.ids.get(i)
            && let Some(client) = &self.client
            && !self
                .members
                .iter()
                .any(|m| m.id == self.me && matches!(m.presence.as_str(), "invisible" | "offline"))
        {
            client.command(Command::Typing(id.clone(), std::time::Instant::now()));
        }
        self.perform(now, redraw)
    }
    /// Sends the scene's next request. Input and worker answers both call
    /// it, so a request queued while an answer is handled goes out with
    /// that answer's wake instead of waiting for the next input.
    /// True when the scene is to be drawn: `redraw`, or anything sent.
    fn perform(&mut self, now: u64, redraw: bool) -> bool {
        let sent = self.send_uploads();
        let press = |chat: &mut ChatScene| chat.take_update_press();
        while let Some(press) = self.chat.as_mut().and_then(press) {
            self.updates.press(press)
        }
        let redraw = self.perform_action(now, redraw);
        // Files the action itself added, such as the chosen ones.
        let added = self.send_uploads();
        // What the input opened may need reading, and in a quiet session no
        // update comes that would ask for it.
        if !self.switching {
            self.refresh_views();
        }
        redraw || sent || added
    }
    /// Starts and stops the uploads that the files over a field asked for,
    /// a channel's or a conversation's. They run beside the scene's one
    /// request, so each file goes up as soon as it is added, as on the web.
    /// True when there were any.
    fn send_uploads(&mut self) -> bool {
        use stellarr_client::chat_ops::{Op, ResultView, uploads::Refusal};
        use stellarr_client::social::{self, Upload, View};
        let Some(chat) = &mut self.chat else {
            return false;
        };
        let private = chat.take_private_uploads();
        let uploads = chat.take_uploads();
        let any = !uploads.is_empty() || !private.is_empty();
        for op in private {
            let file = match &op {
                social::Op::Attach { file, .. } => Some(file.id.clone()),
                _ => None,
            };
            let client = self.client.as_ref();
            let sent = client.is_some_and(|client| client.command(Command::Social(op)));
            if !sent && let Some(file) = file {
                chat.social_result(View::Upload(file, Upload::Failed));
            }
        }
        for (i, op) in uploads {
            let chip = match &op {
                Op::Attach(chip, _) => Some(*chip),
                _ => None,
            };
            let sent = self.client.as_ref().is_some_and(|client| {
                self.ids
                    .get(i)
                    .is_some_and(|id| client.command(Command::Chat(id.clone(), op)))
            });
            if !sent && let Some(chip) = chip {
                chat.chat_result(
                    i,
                    ResultView::ChipFailed {
                        chip,
                        refusal: Refusal::Network,
                    },
                );
            }
        }
        any
    }
    /// Puts a picture on the clipboard, off the window's thread: some
    /// systems have it encoded there. A clipboard that refuses it says
    /// nothing, as on the web.
    fn copy_picture(&mut self, picture: Frame) {
        // Keep ownership of the selection alive on X11.
        if self.clipboard.is_none() {
            self.clipboard = arboard::Clipboard::new().ok()
        }
        std::thread::spawn(move || {
            let image = arboard::ImageData {
                width: picture.width as usize,
                height: picture.height as usize,
                bytes: picture.rgba.into(),
            };
            let _ = arboard::Clipboard::new().and_then(|mut c| c.set_image(image));
        });
    }
    /// Asks the address of an invite whether it is a Stellarr instance. The
    /// app's own client goes on beside it.
    fn ask_instance(&mut self, invite: Invite) {
        let credentials = Credentials {
            origin: invite.origin.clone(),
            username: String::new(),
            password: String::new(),
            server_id: None,
            cache_dir: None,
        };
        let (wake, late) = (self.wake.clone(), self.wake.clone());
        let client = Client::connect(credentials, Access::Probe, move || {
            let _ = wake.send_event(crate::Wake::Client);
        });
        std::thread::spawn(move || {
            std::thread::sleep(PATIENCE);
            let _ = late.send_event(crate::Wake::Client);
        });
        self.asked = Some(Asked {
            invite,
            client: client.ok(),
            at: Instant::now(),
        });
    }
    /// Takes that answer: the address page over the app for an instance, and
    /// the browser for anything else. True when it changed the window.
    fn instance_answered(&mut self, now: u64) -> bool {
        let Some(asked) = &self.asked else {
            return false;
        };
        let answer = match &asked.client {
            None => Some(false),
            Some(client) => client.try_recv().and_then(|update| match update {
                // One with a certificate nobody vouches for may be an
                // instance too. The page shows it once the person goes on.
                Update::Recovery(_) | Update::Certificate(_) => Some(true),
                Update::Ended(_) => Some(false),
                _ => None,
            }),
        };
        let late = asked.at.elapsed() >= PATIENCE;
        let Some(instance) = answer.or(late.then_some(false)) else {
            return false;
        };
        let busy = self.login.is_some() || self.switching || self.signing_out;
        let (Some(Asked { invite, .. }), Some(chat), false) =
            (self.asked.take(), &mut self.chat, busy)
        else {
            return false;
        };
        if instance {
            self.theme.follow(chat);
            let from = self.origin.clone();
            self.login = Some(Login::invited(self.w, self.h, invite, from));
        } else {
            self.act(now, Action::OpenWeb(invite.url), false);
        }
        true
    }
    fn perform_action(&mut self, now: u64, redraw: bool) -> bool {
        match self.chat.as_mut().and_then(ChatScene::take_action) {
            Some(action) => self.act(now, action, redraw),
            None => redraw,
        }
    }
    /// Sends one request of the scene's.
    fn act(&mut self, now: u64, action: Action, redraw: bool) -> bool {
        let Some(chat) = &mut self.chat else {
            return redraw;
        };
        if let Action::CopyPicture(picture) = action {
            self.copy_picture(picture);
            return true;
        }
        if let Action::Invite(invite) = action {
            self.ask_instance(invite);
            return redraw;
        }
        if let Action::Copy(_) | Action::CopySecret(_) | Action::CopyAddress(_) = &action {
            let secret = matches!(action, Action::CopySecret(_));
            let text = match action {
                Action::Copy(text) => text,
                Action::CopyAddress(path) => absolute(&self.origin, path),
                Action::CopySecret(secret) => secret.reveal().to_owned(),
                _ => unreachable!(),
            };
            if !clip(&mut self.clipboard, &text)
                // An open step says it beside its button.
                && !(secret && chat.security_not_copied())
            {
                chat.notice(tr!(
                    "Nie udało się skopiować tekstu.",
                    "Could not copy text.",
                    "Text konnte nicht kopiert werden."
                ));
            }
            return true;
        }
        let Some(client) = &self.client else {
            return redraw;
        };
        match action {
            Action::Language(locale) => {
                // This device starts in it next time, whatever the account
                // answers.
                stellarr_client::language::remember(locale);
                if !client.command(Command::Language(Some(locale))) {
                    chat.language_result(Some(locale), Err(busy()));
                }
            }
            Action::Translation(choice, automatic) => {
                stellarr_client::translation::keep_automatic(automatic, choice.into);
                if !client.command(Command::Translation(choice)) {
                    let refused = stellarr_client::translation::Update::Saved(choice, false);
                    chat.translation_update(refused);
                }
            }
            Action::TranslateByItself(on, into) => {
                stellarr_client::translation::keep_automatic(on, into)
            }
            Action::Copy(_)
            | Action::CopySecret(_)
            | Action::CopyAddress(_)
            | Action::CopyPicture(_)
            | Action::Invite(_) => unreachable!(),
            Action::Ceremony(step) => {
                if !Self::ceremony(client, step) {
                    chat.chat_result(0, stellarr_client::chat_ops::ResultView::Error(busy()));
                }
            }
            Action::SaveCodes { name, text } => {
                if let Some(done) = save_codes(&name, &text) {
                    chat.security_saved(done);
                }
            }
            Action::OpenWeb(url) => {
                let url = absolute(&self.origin, url);
                if let Some(target) = stellarr_client::chat_ops::safe_link(&url)
                    && open::that_detached(target).is_err()
                {
                    chat.notice(tr!(
                        "Nie udało się otworzyć przeglądarki.",
                        "Could not open browser.",
                        "Browser konnte nicht geöffnet werden."
                    ));
                }
            }
            Action::SaveLogs => {
                let wake = self.wake.clone();
                chat.save_logs(move || {
                    let _ = wake.send_event(crate::Wake::Client);
                });
            }
            Action::ShowFile(file) => {
                if !crate::folder::show(&file) {
                    chat.notice(tr!(
                        "Nie udało się otworzyć folderu.",
                        "Could not open the folder.",
                        "Der Ordner konnte nicht geöffnet werden."
                    ));
                }
            }
            Action::Photo(photo) => {
                let (source, want) = (photo.source.clone(), photo.want.clone());
                if !client.command(Command::Photo(photo)) {
                    chat.photo_result(&source, PhotoResult::Failed(want));
                }
            }
            Action::StopSave(file) => {
                client.command(Command::StopSave(file));
            }
            // A chat opened beside its call reads it; nothing waits on this.
            Action::Social(stellarr_client::social::Op::Mark(id)) => {
                client.command(Command::MarkDirect(id));
            }
            Action::Social(op) => {
                let refused = op.refused(busy());
                if !client.command(Command::Social(op)) {
                    chat.social_result(refused);
                }
            }
            Action::ImportTheme => {
                let picker = rfd::FileDialog::new().add_filter("Stellarr", &["json"]);
                if let Some(path) = picker.pick_file() {
                    let wake = self.wake.clone();
                    chat.load_theme(path, move || {
                        let _ = wake.send_event(crate::Wake::Client);
                    });
                }
            }
            Action::PickTheme => {
                let picker = rfd::FileDialog::new().add_filter("CSS", &["css"]);
                if let Some(path) = picker.pick_file() {
                    return self.act(now, Action::ReadTheme(Ask::File(path)), true);
                }
            }
            Action::ReadTheme(ask) => {
                let wake = self.wake.clone();
                chat.read_theme(ask, move || {
                    let _ = wake.send_event(crate::Wake::Client);
                });
            }
            Action::ExportTheme(name) => {
                let picker = rfd::FileDialog::new().add_filter("Stellarr", &["json"]);
                if let Some(path) = picker.set_file_name(name).save_file() {
                    chat.save_theme(path);
                    // A picture for it is fetched first.
                    return self.perform_action(now, true);
                }
            }
            Action::BrowseImage => {
                if let Some(path) = rfd::FileDialog::new()
                    .set_title(tr!("Wybierz obraz", "Choose image", "Bild auswählen"))
                    .add_filter(tr!("Obraz", "Image", "Bild"), chat.picture_endings())
                    .pick_file()
                {
                    let wake = self.wake.clone();
                    chat.image_selected(path, move || {
                        let _ = wake.send_event(crate::Wake::Client);
                    });
                    return self.perform_action(now, true);
                }
            }
            Action::BrowseSound => {
                if let Some(path) = rfd::FileDialog::new()
                    .set_title(tr!("Dodaj dźwięk", "Add sound", "Sound hinzufügen"))
                    .add_filter(
                        tr!("Dźwięk", "Audio", "Audio"),
                        &stellarr_client::voice::board::EXTENSIONS,
                    )
                    .pick_file()
                {
                    chat.sound_selected(path);
                }
            }
            Action::Browse => {
                if let Some(paths) = rfd::FileDialog::new()
                    .set_title(tr!(
                        "Wybierz do 10 załączników",
                        "Choose up to 10 attachments",
                        "Bis zu 10 Anhänge wählen"
                    ))
                    .pick_files()
                {
                    for path in paths {
                        chat.event(Event::Drop(path), now);
                    }
                }
            }
            Action::Lookup(i, token, op) => {
                if !self
                    .ids
                    .get(i)
                    .is_some_and(|id| client.command(Command::Lookup(id.clone(), token, op)))
                {
                    chat.lookup_result(
                        i,
                        token,
                        stellarr_client::chat_ops::ResultView::Error(busy()),
                    );
                }
            }
            Action::Chat(i, op) => {
                if let stellarr_client::chat_ops::Op::Security(task) = &op
                    && task.restarts_session()
                {
                    // Security changes rebuild the scene and may rotate the session.
                    // Never cut a message off or show secrets during capture.
                    let reason = if chat.tapes_waiting()
                        || self.attempts.iter().flatten().any(|a| a.pending)
                    {
                        Some(tr!(
                            "Przed zmianą zabezpieczeń poczekaj, aż wiadomość się wyśle.",
                            "Wait for your message to send before changing security.",
                            "Warte vor Sicherheitsänderungen, bis deine Nachricht gesendet ist."
                        ))
                    } else if chat
                        .voice
                        .as_ref()
                        .is_some_and(|v| v.current.is_some() || v.source().is_some())
                    {
                        Some(tr!(
                            "Przed zmianą zabezpieczeń zakończ połączenie i udostępnianie.",
                            "End calls and sharing before changing security.",
                            "Vor Sicherheitsänderungen Anruf und Freigabe beenden."
                        ))
                    } else {
                        None
                    };
                    if let Some(reason) = reason {
                        chat.chat_result(i, stellarr_client::chat_ops::ResultView::Error(reason));
                        return true;
                    }
                }
                if matches!(
                    &op,
                    stellarr_client::chat_ops::Op::Admin(
                        stellarr_client::chat_ops::admin::Request::Ownership(Some(_))
                    )
                ) && (chat.tapes_waiting()
                    || self.attempts.iter().flatten().any(|a| a.pending)
                    || chat
                        .voice
                        .as_ref()
                        .is_some_and(|v| v.current.is_some() || v.source().is_some()))
                {
                    chat.chat_result(
                        i,
                        stellarr_client::chat_ops::ResultView::Error(tr!(
                            "Zakończ połączenie i poczekaj, aż wiadomość się wyśle.",
                            "End the call and wait for your message to send.",
                            "Lege auf und warte, bis deine Nachricht gesendet ist."
                        )),
                    );
                    return true;
                }
                if matches!(
                    op,
                    stellarr_client::chat_ops::Op::Moderate(
                        stellarr_client::chat_ops::moderation::Task::DeleteChannel(_)
                    )
                ) && (chat.tapes_waiting() || self.attempts.iter().flatten().any(|a| a.pending))
                {
                    chat.chat_result(
                        i,
                        stellarr_client::chat_ops::ResultView::Error(tr!(
                            "Przed usunięciem kanału poczekaj, aż wiadomość się wyśle.",
                            "Wait for your message to send before deleting the channel.",
                            "Warte vor dem Löschen des Kanals, bis deine Nachricht gesendet ist."
                        )),
                    );
                    return true;
                }
                // A file's own button shows that its save did not start.
                let file = match &op {
                    stellarr_client::chat_ops::Op::Download(_, file) => Some(file.clone()),
                    _ => None,
                };
                let refused = op.refused(busy());
                let room = self.ids.get(i).cloned().unwrap_or_default();
                if !client.command(Command::Chat(room, op)) {
                    match file {
                        Some(file) => chat.saving(
                            &file,
                            stellarr_client::chat_ops::saves::Step::Failed(busy()),
                            now,
                        ),
                        None => chat.chat_result(i, refused),
                    }
                }
            }
            Action::Server(i) => {
                // An event waits for its server's room; a refused switch drops it.
                // A made server waits for the switch that lands on it.
                self.created_after = created_for(
                    chat.take_created_after_switch(),
                    self.created_after.take(),
                    &self.servers,
                    i,
                );
                self.open_after = chat
                    .take_event_after_switch()
                    .filter(|(server, _)| *server == i)
                    .and_then(|(_, event)| Some((self.servers.get(i)?.clone(), event)));
                if chat.tapes_waiting() || self.attempts.iter().flatten().any(|a| a.pending) {
                    chat.notice(tr!(
                        "Poczekaj na zakończenie wysyłania.",
                        "Wait for sending to finish.",
                        "Warte auf Versandabschluss."
                    ));
                } else {
                    leave(
                        client,
                        &self.ids,
                        &self.latest,
                        &mut self.read,
                        &mut self.unread,
                        self.open,
                    );
                    if client.command(Command::Server(self.servers[i].clone())) {
                        chat.leave_voice();
                        self.theme.follow(chat);
                        self.switching = true;
                        return true;
                    }
                    chat.notice(busy())
                }
                self.open_after = None;
            }
            Action::Delete(i, id) => {
                if !client.command(Command::Delete(self.ids[i].clone(), id)) {
                    chat.notice(busy())
                }
            }
            Action::Like(i, id, value) => {
                if !client.command(Command::Like(self.ids[i].clone(), id, value)) {
                    chat.notice(busy())
                }
            }
            Action::Send(i, content) => self.compose(i, content, Compose::Post, vec![]),
            Action::Edit(i, target, content) => {
                self.compose(i, content, Compose::Edit(target), vec![])
            }
            Action::Reply(i, target, content) => {
                self.compose(i, content, Compose::Reply(target), vec![])
            }
            Action::Files {
                room,
                reply,
                content,
                files,
            } => self.compose(
                room,
                content,
                reply.map_or(Compose::Post, Compose::Reply),
                files,
            ),
            Action::MarkRead(i) => {
                if let Some(id) = self.ids.get(i) {
                    client.command(Command::MarkRead(id.clone()));
                }
            }
            Action::Select(i) => {
                self.live = false;
                if i != self.open {
                    leave(
                        client,
                        &self.ids,
                        &self.latest,
                        &mut self.read,
                        &mut self.unread,
                        self.open,
                    );
                }
                self.open = i;
                chat.unread(shown(&self.unread, i));
                if !client.command(Command::Select(self.ids[i].clone())) {
                    // Never let the displayed room and the worker's subscription diverge.
                    self.end(tr!(
                        "Nie można zmienić kanału. Zaloguj się ponownie.",
                        "Cannot change channel. Sign in again.",
                        "Kanalwechsel fehlgeschlagen. Erneut anmelden."
                    ));
                }
            }
            Action::Presence(value) => {
                // Shown at once: the choice stands before the server says so,
                // and through a lost connection.
                if !client.command(Command::Presence(value.into())) {
                    chat.notice(busy())
                } else if let Some(m) = self.members.iter_mut().find(|m| m.id == self.me) {
                    m.presence = value.into();
                    self.roster(false);
                }
            }
            Action::CustomStatus(text) => {
                if !client.command(Command::CustomStatus(text)) {
                    chat.notice(busy())
                }
            }
            Action::Logout => {
                // Before the session goes: the worker answers in order.
                if let Some(change) = chat.flush_theme() {
                    client.command(Command::Appearance(Box::new(change)));
                }
                if client.command(Command::Logout) {
                    // The app stays as it is until the worker is done, and
                    // what was being written is no longer kept.
                    chat.leave_voice();
                    self.signing_out = true;
                    self.drafts = Mirror::fresh();
                } else {
                    chat.notice(busy())
                }
            }
        }
        true
    }

    fn compose(&mut self, i: usize, content: String, mode: Compose, files: Vec<String>) {
        // The same words, answer and files again are the same message, so a
        // lost answer cannot post it twice.
        let id = match &self.attempts[i] {
            Some(a) if a.content == content && a.mode == mode && a.files == files => a.id.clone(),
            _ => new_message_id(),
        };
        self.attempts[i] = Some(Attempt {
            id: id.clone(),
            content: content.clone(),
            mode: mode.clone(),
            files: files.clone(),
            pending: true,
        });
        if !self.client.as_ref().unwrap().command(Command::Compose {
            channel_id: self.ids[i].clone(),
            content,
            client_message_id: id,
            mode,
            attachments: files,
        }) {
            self.attempts[i].as_mut().unwrap().pending = false;
            self.chat.as_mut().unwrap().finish_send(i, Some(busy()));
        }
    }

    /// Tells the person what came. True when a click on it wants the window.
    pub fn notifications(
        &mut self,
        window: &winit::window::Window,
        hidden: bool,
        now: u64,
    ) -> bool {
        if self.signing_out {
            self.notices = Default::default();
            self.icon.set(0);
        }
        self.icon.show(window);
        if self.signing_out {
            return false;
        }
        if self.switching {
            self.notices.pause();
            return false;
        }
        let Some(chat) = &mut self.chat else {
            return false;
        };
        self.notices.hidden = hidden || window.is_minimized() == Some(true);
        let away = self.notices.hidden || !window.has_focus();
        // Back in front the count is asked for again, as the web's is.
        if std::mem::replace(&mut self.notices.away, away)
            && !away
            && let Some(client) = &self.client
        {
            client.command(Command::Badge);
        }
        if self.login.is_some() {
            return false;
        }
        self.notices.sync(chat, &self.wake);
        if let Some(ask) = chat.take_popup_ask() {
            self.notices.ask(ask, &self.wake)
        }
        if chat.set_popups(self.notices.popups()) {
            window.request_redraw();
        }
        let clicked = self.notices.take_click();
        let wanted = clicked.is_some();
        if let Some(place) = clicked {
            window.request_redraw();
            self.follow(place, now, true);
        } else if let Some(place) = self.follow_after.take() {
            self.follow(place, now, false);
        }
        wanted
    }
    /// Goes to a notice's place, by way of its server when that is another
    /// one and `travel` allows it.
    fn follow(&mut self, place: Place, now: u64, travel: bool) {
        let Some(chat) = &mut self.chat else {
            return;
        };
        let to = match destination(
            &place,
            &self.servers,
            chat.active_server(),
            &self.ids,
            chat.ringing_channel(),
        ) {
            Some(Some(Follow::Server(_))) if !travel => return,
            Some(to) => to,
            None => return,
        };
        let away = matches!(to, Some(Follow::Server(_)));
        if let Some(action) = chat.follow_alert(to) {
            self.act(now, action, false);
            self.follow_after = (away && self.switching).then_some(place);
        }
    }

    fn roster(&mut self, names_changed: bool) {
        if let Some(chat) = &mut self.chat {
            if names_changed {
                chat.mention_members(&self.members);
            }
            for member in &self.members {
                chat.avatar_url(
                    member.id.clone(),
                    member.avatar_url.clone().unwrap_or_default(),
                );
            }
            chat.roster_members(&self.members);
        }
    }

    fn end(&mut self, reason: &'static str) {
        self.drop_session();
        crate::journal::note(format!("session ended: {reason}"));
        if reason == stellarr_client::FAILED {
            // The panic itself is in the log already, from the hook.
            crate::journal::write("The chat worker stopped on a panic; the session ended.");
            let (w, h, origin) = (self.w, self.h, self.origin.clone());
            self.login
                .get_or_insert_with(|| Login::new(w, h, origin))
                .failed();
            return;
        }
        let login = self.login.get_or_insert_with(|| Self::form(self.w, self.h));
        // Signing out as asked needs no word.
        let said = if reason == stellarr_client::SIGNED_OUT {
            ""
        } else {
            worker_message(reason)
        };
        // A new form asks its instance again, so it offers every way in.
        let action = login.restart(said);
        self.login_action(action);
    }
    /// Has what changed in the fields since the last look kept.
    pub fn keep_drafts(&mut self) {
        self.mirror_drafts(|kept, chat, rooms| kept.compare(chat, rooms))
    }
    /// Brings back what is kept for the fields the scene has now.
    fn fill_drafts(&mut self) {
        self.mirror_drafts(|kept, chat, rooms| kept.fill(chat, rooms))
    }
    fn mirror_drafts(
        &mut self,
        look: impl FnOnce(&mut Mirror, &mut ChatScene, Rooms) -> Vec<crate::drafts::Change>,
    ) {
        let (Some(chat), false) = (&mut self.chat, self.me.is_empty()) else {
            return;
        };
        let Some(server) = self.servers.get(chat.active_server()) else {
            return;
        };
        let rooms = Rooms {
            server,
            ids: &self.ids,
        };
        let changes = look(&mut self.drafts, chat, rooms);
        if let Some(ticket) = self.drafts.ticket() {
            for (place, draft) in changes {
                stellarr_client::drafts::save(ticket, place, draft)
            }
        }
    }
    /// What the drafts' keeper says. True when the scene changed.
    fn draft_news(&mut self) -> bool {
        let mut heard = false;
        while let Some(news) = stellarr_client::drafts::news() {
            heard = true;
            if let Some((place, saved)) = self.drafts.hear(news)
                && let Some(chat) = &mut self.chat
                && let Some(server) = self.servers.get(chat.active_server())
                && let Some(spot) = (Rooms {
                    server,
                    ids: &self.ids,
                })
                .spot(&place)
            {
                chat.draft_saved(spot, saved)
            }
        }
        if heard {
            self.fill_drafts()
        }
        heard
    }
    /// The app is closing: a message on its way gets up to `patience` to be
    /// confirmed, so its words do not come back at the next start, and what
    /// waits in the fields is written.
    pub fn close(&mut self, now: u64, patience: std::time::Duration) {
        let end = std::time::Instant::now() + patience;
        // What the server does not take in time goes up at the next start.
        if !self.switching && !self.signing_out {
            self.save_theme(now, true)
        }
        while self
            .chat
            .as_ref()
            .is_some_and(|c| c.sending() || c.saving_theme())
            && self.client.is_some()
            && std::time::Instant::now() < end
        {
            if self.receive(now).is_none() {
                std::thread::sleep(std::time::Duration::from_millis(5))
            }
        }
        self.keep_drafts();
        self.notices = Default::default();
        crate::notices::settle(patience / 5);
        stellarr_client::drafts::finish(
            end.saturating_duration_since(std::time::Instant::now())
                .max(patience / 3),
        )
    }
    /// Lets the session go with everything shown from it.
    fn drop_session(&mut self) {
        self.keep_drafts();
        self.drafts = Mirror::fresh();
        // Nothing can be sent any more, but this device keeps the theme.
        if let Some(chat) = &mut self.chat {
            chat.flush_theme();
            self.theme.follow(chat);
        }
        self.switching = false;
        self.open_after = None;
        self.follow_after = None;
        self.asked = None;
        self.created_after = None;
        self.notices = Default::default();
        self.icon.set(0);
        self.me.clear();
        self.members.clear();
        self.servers.clear();
        self.unread.clear();
        self.latest.clear();
        self.read.clear();
        self.open = 0;
        self.signing_out = false;
        self.chat = None;
        self.client = None;
        self.ids.clear();
        self.attempts.clear();
        stellarr_demo::language::reset();
    }
    /// Stops what the chat's activity runs, waiting up to `patience`: the
    /// app is closing.
    pub fn stop_activities(&mut self, patience: std::time::Duration) {
        if let Some(chat) = &mut self.chat {
            chat.stop_activities(patience)
        }
    }
    /// Takes in what the workers finished and says which windows it
    /// changed, None when nothing any window shows did.
    pub fn receive(&mut self, now: u64) -> Option<Cause> {
        if self.instance_answered(now) {
            return Some(Cause::Input);
        }
        // What the chat's own workers finished: a theme file, which colours
        // every window, a picture to frame, and an activity page, drawn in
        // the main one.
        let (theme, page) = self.chat.as_mut().map_or((false, false), |chat| {
            let page = chat.receive_activity(now) | chat.receive_saved_logs();
            (chat.receive_theme_file(), page | chat.receive_crop())
        });
        let own = if theme {
            Some(Cause::Input)
        } else if self.draft_news() {
            Some(Cause::Update)
        } else {
            page.then_some(Cause::Room)
        };
        // The worker posts one wake per successful enqueue. Bound UI work per turn.
        let Some(update) = self.next_update() else {
            // What those raised, such as a page's copy, goes out at once.
            if own.is_some()
                && !self.switching
                && !self.signing_out
                && self.login.is_none()
                && self.perform(now, false)
            {
                return both(own, Some(Cause::Update));
            }
            return own;
        };
        let mut changed = reach(&update);
        match update {
            Update::Alerts(settings) => {
                if let Some(chat) = &mut self.chat {
                    chat.muted_channels(settings.muted_channel_ids.iter().flatten().flatten());
                }
                self.notices.settings = settings
            }
            Update::Account(account) => {
                if let Some(chat) = &mut self.chat {
                    chat.know_account(*account)
                }
            }
            Update::Post(post) => {
                if self.live
                    && !self.switching
                    && self.login.is_none()
                    && let Some(chat) = &mut self.chat
                    && let Some(me) = self.members.iter().find(|m| m.id == self.me)
                    && let Some(index) = self.ids.iter().position(|id| id == &post.channel)
                {
                    let server = self.servers.get(chat.active_server());
                    let server = server.cloned().unwrap_or_default();
                    self.notices
                        .post(post, me, chat, (&server, index), &self.wake)
                }
            }
            Update::RosterBots(bots) => {
                if let Some(chat) = &mut self.chat {
                    chat.roster_bots(bots);
                }
            }
            Update::Badge(badge) => {
                self.icon.set(badge.unread);
                self.notices.counted(badge);
            }
            Update::Entry(entry) => {
                if let Some(client) = &self.client
                    && self.notices.asks(&entry)
                {
                    client.command(Command::Refresh(vec![Read {
                        user: self.me.clone(),
                        server: entry.server,
                        channel: String::new(),
                        nonce: String::new(),
                        target: Target::Entry(entry.sequence),
                    }]));
                }
            }
            Update::Ended(msg) => self.end(msg),
            Update::Certificate(refusal) => {
                crate::journal::note(match &refusal.pinned {
                    Some(_) => "the server's certificate is not the trusted one",
                    None => "the server's certificate is vouched for by nobody",
                });
                // The card takes the place of the form's own retry, which
                // would only meet the same certificate again.
                self.drop_session();
                let (w, h, origin) = (self.w, self.h, refusal.origin.clone());
                self.login
                    .get_or_insert_with(|| Login::new(w, h, origin))
                    .certificate(refusal);
            }
            Update::Browser(url) => {
                let failed = tr!(
                    "Nie udało się otworzyć przeglądarki.",
                    "Could not open browser.",
                    "Browser konnte nicht geöffnet werden."
                );
                let opened = open::that_detached(url).is_ok();
                // A change in the security settings stays signed in: the
                // pane waits for the browser, or leaves the wait at once.
                if !self.changing_security() {
                    if !opened {
                        self.end(failed)
                    }
                } else if opened {
                    self.tell_security(SecurityTold::Browser)
                } else {
                    if let Some(chat) = &mut self.chat {
                        chat.notice(failed);
                    }
                    if let Some(client) = &self.client {
                        Self::ceremony(client, stellarr_demo::Ceremony::Cancel);
                    }
                }
            }
            Update::ProviderProof(names) => self.tell_security(SecurityTold::Provider(names)),
            Update::Recovery(result) => {
                self.client = None;
                // An app read anew whose session the server no longer takes.
                if self.chat.is_some() {
                    self.drop_session()
                }
                if let Some(login) = &mut self.login {
                    let next = login.recovery(result);
                    self.login_action(next)
                }
            }
            Update::Founding => {
                if let Some(login) = &mut self.login {
                    login.founding()
                }
            }
            Update::Founded(link) => {
                if let Some(login) = &mut self.login {
                    login.founded(link)
                }
            }
            // Steps of a change made in the security settings go to that pane;
            // steps of a sign-in go to the login screen.
            Update::Enrollment(state) => {
                if let Some(chat) = &mut self.chat {
                    chat.leave_voice()
                }
                if self.changing_security() {
                    self.tell_security(SecurityTold::Step(state))
                } else {
                    let next = self
                        .login
                        .get_or_insert_with(|| Login::new(self.w, self.h, String::new()))
                        .enrollment(state);
                    self.login_action(next);
                }
            }
            Update::PasswordProof(problem) => self.tell_security(SecurityTold::Password(problem)),
            Update::EnrollmentCancelled => {
                if let Some(chat) = &mut self.chat {
                    chat.security_cancelled();
                    self.login = None;
                }
            }
            Update::ChallengeWithKey(methods) if self.changing_security() => {
                self.tell_security(SecurityTold::Ways(methods, true))
            }
            Update::Challenge(methods) if self.changing_security() => {
                self.tell_security(SecurityTold::Ways(methods, false))
            }
            Update::ChallengeWithKey(methods) => {
                self.login
                    .get_or_insert_with(|| Login::new(self.w, self.h, String::new()))
                    .challenge_with_key(methods);
            }
            Update::Challenge(methods) => {
                self.login
                    .get_or_insert_with(|| Login::new(self.w, self.h, String::new()))
                    .challenge(methods);
            }
            // Setting a method up in the settings offers the web's box; the
            // sign-in's step shows it and the button.
            Update::TrustedDevice { days, known } => {
                if self.changing_security() {
                    self.tell_security(SecurityTold::Trust(days))
                } else if let Some(login) = &mut self.login {
                    login.trusted_device(days, known)
                }
            }
            Update::Asked(someone) => {
                if let Some(login) = &mut self.login {
                    login.asked(someone)
                }
            }
            Update::MailCode { sent, wait } => {
                if self.changing_security() {
                    self.tell_security(SecurityTold::Mailed { sent, wait })
                } else if let Some(login) = &mut self.login {
                    login.mailed(sent, wait)
                }
            }
            Update::ChallengeMessage(message) => {
                if self.changing_security() {
                    self.tell_security(SecurityTold::Refused(message))
                } else if let Some(login) = &mut self.login {
                    login.challenge_message(worker_message(message))
                }
            }
            _ if self.signing_out => {}
            // The app is read from its start, or again once access to it
            // changed: its outline stands for it until the new scene, which
            // takes the drafts of the one behind.
            Update::Status("Opening") => match &mut self.login {
                Some(login) => login.opening(),
                None => {
                    if let Some(chat) = &self.chat {
                        self.theme.follow(chat)
                    }
                    self.login = Some(Login::waiting(self.w, self.h, self.origin.clone()))
                }
            },
            Update::Stopped(stop) => {
                if self.chat.is_some() {
                    // The worker waits for what the person does about it.
                    let client = self.client.take();
                    self.drop_session();
                    self.client = client;
                    self.login.take_if(|login| !login.over_app());
                }
                let (w, h, origin) = (self.w, self.h, self.origin.clone());
                self.login
                    .get_or_insert_with(|| Login::new(w, h, origin))
                    .stopped(stop);
            }
            Update::Voice(update) => {
                if let Some(chat) = &mut self.chat
                    && !chat.voice_update(update)
                {
                    changed = None
                }
            }
            Update::Language(change, result) => {
                if let Some(chat) = &mut self.chat {
                    chat.language_result(change, result)
                }
            }
            Update::Translation(update) => {
                if let Some(chat) = &mut self.chat {
                    chat.translation_update(update)
                }
            }
            Update::Appearance(result) => {
                if let Some(chat) = &mut self.chat {
                    chat.theme_saved(result.is_ok());
                }
                // One chosen meanwhile waited for this answer.
                if !self.switching {
                    self.save_theme(now, false)
                }
            }
            Update::Bootstrap {
                layout,
                voice,
                server,
                me,
                channels,
                members,
                permissions,
                details,
                servers,
                me_id,
            } => {
                self.keep_drafts();
                if self.me == me_id {
                    self.notices.pause();
                } else {
                    self.notices = Default::default();
                }
                self.switching = false;
                self.live = false;
                let mut previous = self.chat.take().filter(|_| self.me == me_id);
                let same = previous
                    .as_ref()
                    .is_some_and(|chat| self.servers.get(chat.active_server()) == Some(&server.id));
                let old_ids = std::mem::take(&mut self.ids);
                self.me = me_id;
                self.members = members;
                self.unread = vec![0; channels.len()];
                self.latest = vec![None; channels.len()];
                self.read = vec![None; channels.len()];
                // The worker keeps its subscription at index zero.
                self.open = 0;
                let (ids, names) = channels.into_iter().map(|c| (c.id, c.name)).unzip();
                self.ids = ids;
                self.attempts = (0..self.ids.len()).map(|_| None).collect();
                // The address page of an invite stays over the app read anew.
                let mut page = self.login.take_if(|login| login.over_app());
                if let Some(page) = &mut page {
                    page.app_open()
                }
                let invited = std::mem::replace(&mut self.login, page)
                    .and_then(|mut login| login.unread_invite());
                let mut chat = ChatScene::connected(self.w, self.h, server.name, me, names);
                let current = servers
                    .iter()
                    .position(|v| v.id == server.id)
                    .unwrap_or_default();
                let icons = servers
                    .iter()
                    .map(|v| v.icon_url.clone())
                    .collect::<Vec<_>>();
                let (ids, names) = servers.into_iter().map(|v| (v.id, v.name)).unzip();
                self.servers = ids;
                chat.pointer_coarse(self.coarse);
                chat.system_scheme(self.theme.system_light());
                if let Some(old) = &mut previous {
                    chat.adopt_theme(old);
                    chat.adopt_translations(old);
                } else {
                    let kept = stellarr_client::chat_ops::appearance::kept::location();
                    chat.kept_theme(kept, &self.me);
                }
                if let Some(client) = &self.client {
                    client.command(Command::Chat(
                        self.ids.first().cloned().unwrap_or_default(),
                        stellarr_client::chat_ops::Op::Appearance,
                    ));
                }
                chat.composer_permissions(permissions);
                chat.me_id(self.me.clone());
                chat.signed_in_to(&self.origin);
                chat.voice = Some(*voice);
                chat.activity_dock(stellarr_client::chat_ops::activities::dock::location());
                chat.recent_reactions(stellarr_client::recent_reactions::location(&self.origin));
                chat.kept_layout(stellarr_client::layout::location());
                let wake = std::sync::Mutex::new(self.wake.clone());
                chat.activity_pages(move || {
                    if let Ok(wake) = wake.lock() {
                        let _ = wake.send_event(crate::Wake::Client);
                    }
                });
                chat.servers(names, current);
                if let Some(old) = &previous {
                    chat.keep_server_focus(old);
                }
                for (i, path) in icons.into_iter().enumerate() {
                    chat.server_icon(i, path);
                }
                chat.channels(details);
                chat.navigation(layout, &self.ids);
                if let Some(old) = &mut previous {
                    chat.adopt_direct_drafts(old);
                    chat.adopt_updates(old);
                }
                if let Some(mut old) = previous.filter(|_| same) {
                    chat.adopt_security(&mut old);
                    chat.restore_drafts(old, &old_ids, &self.ids);
                }
                chat.unread(shown(&self.unread, self.open));
                chat.invalidate(stellarr_client::live::Changes {
                    inbox: true,
                    account_queue: true,
                    events: true,
                    ..Default::default()
                });
                if let Some((_, event)) = self.open_after.take().filter(|(id, _)| *id == server.id)
                {
                    chat.open_event(event);
                }
                if let Some((name, about)) = landed(&mut self.created_after, &server.id) {
                    chat.open_created_server(name, about);
                }
                if let Some(link) = invited {
                    chat.open_own_invite(&link);
                }
                self.chat = Some(chat);
                self.drafts.replaced(&self.me);
                self.fill_drafts();
                self.roster(true);
            }
            Update::Direct(message) => {
                let told = crate::notices::conversation(&message, &self.me);
                if let Some(chat) = &mut self.chat {
                    if let Some(id) = chat.incoming(message) {
                        // Read where it arrived, so there is nothing to tell.
                        if let Some(client) = &self.client {
                            client.command(Command::MarkDirect(id));
                        }
                    } else if let Some(id) = told {
                        self.notices.direct(id, &self.wake);
                    }
                }
            }
            Update::Social(result) => {
                if let stellarr_client::social::View::Emoji(values) = &result
                    && self
                        .chat
                        .as_mut()
                        .is_some_and(|chat| chat.channel_emoji(values))
                {
                    return both(own, changed);
                }
                if let Some(chat) = &mut self.chat
                    && let Some(id) = chat.social_result(result)
                    && let Some(client) = &self.client
                {
                    client.command(Command::MarkDirect(id));
                }
                if let (Some(chat), Some(client)) = (&mut self.chat, &self.client)
                    && let Some(op) = chat.take_profile_send()
                    && !client.command(Command::Social(op))
                {
                    chat.social_result(stellarr_client::social::View::Error(busy()));
                }
            }
            Update::ServerUpdated(server) => {
                if let Some(i) = self.servers.iter().position(|id| id == &server.id)
                    && let Some(chat) = &mut self.chat
                {
                    chat.rename_server(i, server.name);
                    chat.server_icon(i, server.icon_url);
                }
            }
            Update::Servers(servers) => {
                if let Some(chat) = &mut self.chat {
                    let ids = servers.iter().map(|s| s.id.clone()).collect();
                    let old = std::mem::replace(&mut self.servers, ids);
                    let servers = servers.into_iter().map(|s| (s.name, s.icon_url));
                    chat.list_servers(servers.collect(), |i| {
                        let id = old.get(i)?;
                        self.servers.iter().position(|s| s == id)
                    });
                    // A notice opens its server by the place in the list.
                    chat.invalidate(stellarr_client::live::Changes {
                        inbox: true,
                        ..Default::default()
                    });
                }
            }
            Update::Withheld(layout) => {
                if let Some(chat) = &mut self.chat {
                    for (count, id) in self.unread.iter_mut().zip(&self.ids) {
                        if !layout.rooms.iter().any(|r| r.id == *id) {
                            *count = 0;
                        }
                    }
                    chat.withhold(layout, &self.ids);
                    chat.unread(shown(&self.unread, self.open));
                }
            }
            Update::ChannelLayout { layout, context } => {
                let mut people = None;
                if let Some(chat) = &mut self.chat {
                    if let Some(context) = context {
                        chat.rename_server(chat.active_server(), context.server.name);
                        chat.server_icon(chat.active_server(), context.server.icon_url);
                        chat.composer_permissions(context.permissions);
                        if let Some(v) = &mut chat.voice {
                            v.seat_lists(context.voice);
                        }
                        people = Some(context.members);
                    }
                    let known = self.ids.len();
                    // A room no longer listed was deleted or hidden: its
                    // counts and an unsent message go with it. The scene
                    // moves off it if it was open, and the worker has
                    // already left it.
                    for (i, id) in self.ids.iter().enumerate() {
                        if !layout.rooms.iter().any(|r| r.kind == "text" && r.id == *id) {
                            self.unread[i] = 0;
                            self.latest[i] = None;
                            self.read[i] = None;
                            self.attempts[i] = None;
                        }
                    }
                    for room in layout.rooms.iter().filter(|r| r.kind == "text") {
                        if !self.ids.contains(&room.id) {
                            self.ids.push(room.id.clone());
                            self.latest.push(None);
                            self.read.push(None);
                            self.unread.push(0);
                            self.attempts.push(None);
                        }
                    }
                    chat.navigation(layout, &self.ids);
                    chat.unread(shown(&self.unread, self.open));
                    // A message or a draft may already wait for a channel
                    // just learned.
                    if self.ids.len() > known {
                        let here = self.servers.get(chat.active_server());
                        let ids = &self.ids;
                        chat.place_scheduled_again(|row| place_scheduled(row, ids, here));
                        self.fill_drafts();
                    }
                }
                if let Some(people) = people.filter(|people| *people != self.members) {
                    self.members = people;
                    self.roster(true);
                }
            }
            Update::Threads(channel, threads) => {
                if let Some(i) = self.ids.iter().position(|id| id == &channel)
                    && let Some(chat) = &mut self.chat
                {
                    chat.channel_threads(i, threads)
                }
            }
            Update::Running(running) => {
                if let Some(chat) = &mut self.chat {
                    chat.activities_running(running)
                }
            }
            Update::RunningChanged(channel, live) => {
                if let Some(chat) = &mut self.chat {
                    chat.activity_running(channel, live)
                }
            }
            Update::ThreadMetadata(channel, message) => {
                if let Some(i) = self.ids.iter().position(|id| id == &channel)
                    && let Some(chat) = &mut self.chat
                {
                    chat.thread_metadata(i, &message)
                }
            }
            Update::ThreadChanged(channel, change) => {
                if let Some(i) = self.ids.iter().position(|id| id == &channel)
                    && let Some(chat) = &mut self.chat
                {
                    chat.thread_changed(i, change)
                }
            }
            Update::Lookup(channel, token, result) => {
                if let Some(i) = self.ids.iter().position(|id| id == &channel)
                    && let Some(chat) = &mut self.chat
                {
                    chat.lookup_result(i, token, result);
                    older_page(chat, self.client.as_ref(), &self.ids);
                }
            }
            Update::Saving(file, step) => {
                if let Some(chat) = &mut self.chat {
                    chat.saving(&file, step, now)
                }
            }
            Update::Chat(channel, mut result) => {
                if let Some(i) = asker(&self.ids, &channel, &result)
                    && let Some(chat) = &mut self.chat
                {
                    use stellarr_client::chat_ops::ResultView;
                    if let ResultView::Agenda(view) = &mut result {
                        let here = self.servers.get(chat.active_server());
                        place_rows(view, &self.ids, &self.servers, here);
                    }
                    if let ResultView::Servers(response) = &result
                        && chat.accepts_server_reply(i, response, now)
                        && let Some(server) = response.joined()
                    {
                        if !self.servers.contains(&server.id) {
                            self.servers.push(server.id.clone());
                            chat.add_server(server.name);
                        }
                        chat.import_destination(
                            self.servers.iter().position(|id| id == &server.id),
                        );
                    }
                    chat.chat_result(i, result)
                }
            }
            Update::Changed(changes) => {
                if let Some(chat) = &mut self.chat {
                    chat.invalidate(changes);
                }
            }
            Update::Scheduled(mut change) => {
                if let Some(chat) = &mut self.chat {
                    if let stellarr_client::live::Queued::Changed(row) = &mut change {
                        let here = self.servers.get(chat.active_server());
                        place_scheduled(row, &self.ids, here);
                    }
                    chat.hear_scheduled(change);
                }
            }
            Update::Heard(heard) => {
                if let Some(chat) = &mut self.chat {
                    chat.hear(heard);
                }
            }
            Update::Refreshed(response) => {
                let (read, mut result) = *response;
                if let Ok(Page::News(news)) = result {
                    if let (Some(news), Some(chat)) = (news, &self.chat)
                        && self.me == read.user
                    {
                        let here = self.servers.get(chat.active_server()) == Some(&read.server);
                        self.notices.news(news, read.server, here, &self.wake);
                    }
                    return own;
                }
                if let Ok(Page::Agenda(view)) = &mut result {
                    let here =
                        (self.chat.as_ref()).and_then(|c| self.servers.get(c.active_server()));
                    place_rows(view, &self.ids, &self.servers, here);
                }
                if let Some(chat) = &mut self.chat
                    && self.me == read.user
                    && self.servers.get(chat.active_server()) == Some(&read.server)
                {
                    chat.refreshed(&self.ids, read, result);
                }
            }
            Update::Wallpaper(wallpaper) => {
                if let Some(chat) = &mut self.chat {
                    chat.set_wallpaper(wallpaper)
                }
            }
            Update::ReducedMotion(value) => {
                if let Some(chat) = &mut self.chat {
                    chat.set_reduced_motion(value)
                }
            }
            Update::DeveloperMode(value) => {
                if let Some(chat) = &mut self.chat {
                    chat.set_developer_mode(value)
                }
            }
            Update::ServerAge(age) => {
                if let Some(chat) = &mut self.chat {
                    let file = stellarr_client::age::location(&self.origin);
                    chat.old_server_update(age, file)
                }
            }
            Update::Gif(update) => {
                if let Some(chat) = &mut self.chat {
                    chat.gif_update(update)
                }
            }
            Update::Photo(_, PhotoResult::Copy(picture)) => self.copy_picture(picture),
            Update::Photo(source, result) => {
                if let Some(chat) = &mut self.chat {
                    chat.photo_result(&source, result)
                }
            }
            Update::EmojiImages(catalog) => {
                if let Some(chat) = &mut self.chat {
                    chat.emoji_images(catalog);
                }
            }
            Update::Image(url, w, h, rgba) => {
                if let Some(chat) = &mut self.chat {
                    chat.image(url, w, h, rgba);
                }
            }
            Update::Face(path, side, rgba) => {
                if let Some(chat) = &mut self.chat {
                    chat.face_came(path, side, rgba);
                }
            }
            Update::Wants(pictures, sounds, faces, playing) => {
                if let Some(chat) = &mut self.chat {
                    chat.picture_wants(pictures);
                    chat.sound_wants(sounds);
                    chat.face_asks(faces);
                    chat.player_rows(playing);
                }
            }
            Update::Still(path, picture) => {
                if let Some(chat) = &mut self.chat {
                    chat.still(path, picture);
                }
            }
            Update::Wave(file, wave) => {
                if let Some(chat) = &mut self.chat {
                    chat.wave(file, wave);
                }
            }
            Update::SwitchFailed => {
                self.switching = false;
                self.follow_after = None;
                self.created_after = None;
                if let Some(chat) = &mut self.chat {
                    chat.notice(tr!(
                        "Nie można otworzyć serwera lub brak kanałów tekstowych.",
                        "Cannot open server or no text channels available.",
                        "Server nicht verfügbar oder keine Textkanäle."
                    ));
                }
            }
            Update::Typing(n) => {
                let ttl = n
                    .until
                    .saturating_duration_since(std::time::Instant::now())
                    .as_millis() as u64;
                let room = self.ids.iter().position(|id| *id == n.channel_id);
                let heard = self.live && !self.switching && ttl > 0;
                let chat = self.chat.as_mut().filter(|_| heard);
                let typed = chat.is_some_and(|chat| match room {
                    Some(i) => chat.on_typing(i, n.user_id, n.display_name, now + ttl),
                    None => {
                        let talk = &n.channel_id;
                        chat.on_private_typing(talk, n.user_id, n.display_name, now + ttl)
                    }
                });
                return both(own, changed.filter(|_| typed));
            }
            Update::Removed(id) => {
                if let Some(c) = &mut self.chat {
                    c.remove_typist(&id)
                }
                self.members.retain(|m| m.id != id);
                self.roster(true);
            }
            Update::Profile(member) => {
                if let Some(m) = self.members.iter_mut().find(|m| m.id == member.id) {
                    *m = member;
                    self.roster(true);
                }
            }
            Update::CustomStatus(text) => {
                if let Some(m) = self.members.iter_mut().find(|m| m.id == self.me) {
                    m.custom_status = (!text.is_empty()).then_some(text);
                    self.roster(false);
                }
            }
            Update::Presence(id, status) => {
                if let Some(chat) = &mut self.chat {
                    chat.social_presence(&id, &status);
                }
                if let Some(m) = self.members.iter_mut().find(|m| m.id == id)
                    && m.presence != status
                {
                    m.presence = status;
                    self.roster(false);
                }
            }
            Update::Read(_) => {}
            Update::Unread(id, count) => {
                if let Some(i) = self.ids.iter().position(|c| c == &id)
                    && let Some(chat) = &mut self.chat
                    && self.unread[i] != count
                {
                    self.unread[i] = count;
                    chat.unread(shown(&self.unread, self.open));
                } else {
                    // The rail shows that count already, or has no such room.
                    changed = None;
                }
            }
            Update::Snapshot {
                channel_id,
                messages,
                has_older,
                unread_from,
            } => {
                if let Some(chat) = &mut self.chat
                    && let Some(i) = self.ids.iter().position(|id| id == &channel_id)
                {
                    self.latest[i] = messages.last().map(|m| m.id.clone());
                    chat.unread_from(i, unread_from);
                    chat.snapshot(i, messages.iter().map(|m| row(m, &self.me)), has_older);
                    older_page(chat, self.client.as_ref(), &self.ids);
                }
            }
            Update::Error(msg) => {
                if let Some(chat) = &mut self.chat {
                    chat.notice(worker_message(msg))
                }
            }
            Update::Status(status) => {
                if status == "Reconnecting" {
                    self.notices = Default::default();
                    if let Some(chat) = &mut self.chat {
                        chat.clear_ringing()
                    }
                }
                self.live = status == "Live";
                if let Some(chat) = &mut self.chat {
                    chat.reconnecting(status == "Reconnecting");
                    if self.live {
                        chat.invalidate_threads()
                    }
                    if !self.live {
                        chat.clear_profile_input();
                        chat.clear_typing()
                    }
                }
            }
            Update::Sent(id) => self.finish(id, None),
            Update::SendFailed(id, error) => self.finish(id, Some(worker_message(error))),
        }
        if self.live
            && !self.switching
            && !self.signing_out
            && let (Some(chat), Some(client)) = (&mut self.chat, &self.client)
            && self.servers.get(chat.active_server()).is_some()
        {
            chat.sync_threads(client, &self.ids)
        }
        self.refresh_views();
        // A request the scene had waiting may change what it shows.
        if !self.switching && !self.signing_out && self.login.is_none() && self.perform(now, false)
        {
            changed = both(changed, Some(Cause::Update));
        }
        both(own, changed)
    }
    /// Reads again what is open or counted and has changed since.
    fn refresh_views(&mut self) {
        if !self.signing_out
            && let (Some(chat), Some(client)) = (&mut self.chat, &self.client)
            && let Some(server) = self.servers.get(chat.active_server())
        {
            chat.refresh_open_views(client, &self.me, server, &self.ids);
        }
    }
    /// The next update: the benchmark's, then the worker's.
    fn next_update(&mut self) -> Option<Update> {
        #[cfg(feature = "stage-bench")]
        if let Some(update) = self.bench.pop_front() {
            return Some(update);
        }
        self.client.as_ref().and_then(Client::try_recv)
    }
    fn finish(&mut self, id: String, error: Option<&str>) {
        if let Some(chat) = &mut self.chat
            && let Some(i) = self
                .attempts
                .iter()
                .position(|a| a.as_ref().is_some_and(|a| a.id == id))
        {
            if error.is_none() {
                self.attempts[i] = None;
            } else if let Some(attempt) = &mut self.attempts[i] {
                attempt.pending = false;
            }
            chat.finish_send(i, error);
        }
    }
}

#[test]
fn an_activity_answers_even_when_the_room_that_asked_is_gone() {
    use stellarr_client::chat_ops::{ResultView, activities::View};
    let ids = ["a".to_string(), "b".to_string()];
    let refused = View::Unlisted("personal".into(), 0, "");
    let list = ResultView::Activity(Box::new(refused));
    assert_eq!(asker(&ids, "b", &list), Some(1));
    assert_eq!(asker(&ids, "gone", &list), Some(0));
    // Asked with no room at all, answered after the first one appeared.
    assert_eq!(asker(&ids, "", &list), Some(0));
    assert_eq!(asker(&ids, "gone", &ResultView::Done), None);
    assert_eq!(asker(&[], "", &ResultView::Done), Some(0));
}

#[test]
fn a_made_server_waits_for_the_switch_that_lands_on_it() {
    let servers = ["s1".to_string(), "s2".to_string()];
    let made = || Some((1, "Klub".to_string(), "Gramy".to_string()));
    let kept = created_for(made(), None, &servers, 1);
    assert_eq!(kept, Some(("s2".into(), "Klub".into(), "Gramy".into())));
    // A refused switch keeps it for the next switch to that server, and the
    // session coming back where it is leaves it waiting.
    assert_eq!(created_for(None, kept.clone(), &servers, 1), kept);
    let mut armed = kept.clone();
    assert_eq!(landed(&mut armed, "s1"), None);
    assert_eq!(armed, kept);
    assert_eq!(
        landed(&mut armed, "s2"),
        Some(("Klub".into(), "Gramy".into()))
    );
    assert_eq!(armed, None);
    // A switch elsewhere forgets it, as does a dialog's server that is not
    // the one switched to.
    assert_eq!(created_for(None, kept, &servers, 0), None);
    assert_eq!(created_for(made(), None, &servers, 0), None);
    assert_eq!(created_for(made(), None, &servers, 5), None);
}

#[test]
fn what_only_the_rooms_show_leaves_the_stage_window_be() {
    use stellarr_client::voice::Update as Call;
    // A read changes nothing on screen; counts, presence and messages show
    // in the main window only.
    assert_eq!(reach(&Update::Read("c".into())), None);
    for update in [
        Update::Unread("c".into(), 2),
        Update::Presence("u".into(), "idle".into()),
        Update::Sent("m".into()),
        Update::ThreadMetadata("c".into(), "m".into()),
        Update::Still("/assets/a".into(), None),
        Update::Error("busy"),
    ] {
        assert_eq!(reach(&update), Some(Cause::Room), "{update:?}");
    }
    // A person leaving, a picture that may be an avatar on the stage, the
    // call itself and a result not looked into reach both windows.
    for update in [
        Update::Removed("u".into()),
        Update::Image("u".into(), 1, 1, vec![0; 4]),
        Update::Voice(Call::Connected(1)),
        Update::ReducedMotion(true),
        Update::SwitchFailed,
        Update::Servers(vec![]),
    ] {
        assert_eq!(reach(&update), Some(Cause::Update), "{update:?}");
    }
    // A theme colours picture in picture too.
    let theme = stellarr_client::chat_ops::ResultView::Theme(None);
    assert_eq!(reach(&Update::Chat("c".into(), theme)), Some(Cause::Input));
}

#[test]
fn a_notice_leads_to_its_place_by_way_of_its_server() {
    let ids = |of: &[&str]| of.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let (servers, channels) = (ids(&["s1", "s2"]), ids(&["c1", "c2"]));
    let go = |place, ringing| destination(&place, &servers, 1, &channels, ringing);
    let channel = |server: &str, id: &str| Place::Channel {
        server: server.into(),
        id: id.into(),
    };
    let event = |server: &str| Place::Event {
        server: server.into(),
        id: "e".into(),
    };
    let to = |follow| Some(Some(follow));
    assert_eq!(go(channel("s2", "c2"), None), to(Follow::Channel(1)));
    assert_eq!(go(channel("s1", "c9"), None), to(Follow::Server(0)));
    assert_eq!(go(event("s2"), None), to(Follow::Event("e".into())));
    assert_eq!(go(event("s1"), None), to(Follow::Server(0)));
    // A private conversation is on no server.
    let direct = Place::Direct("dm".into());
    assert_eq!(go(direct, None), to(Follow::Direct("dm".into())));
    // A channel deleted since, a server left since, a call that ended.
    assert_eq!(go(channel("s2", "c9"), None), None);
    assert_eq!(go(event("s9"), None), None);
    let call = || Place::Call("dm".into());
    assert_eq!(go(call(), Some("dm")), Some(None));
    assert_eq!(go(call(), Some("other")), None);
}

#[test]
fn the_channel_on_screen_shows_no_unread_count() {
    assert_eq!(shown(&[3, 5, 0], 1), [3, 0, 0]);
    assert_eq!(shown(&[3, 5], 0), [0, 5]);
    // A server without text channels has nothing to hide.
    assert!(shown(&[], 0).is_empty());
}

#[cfg(test)]
mod tests {
    use super::place_rows;
    use stellarr_client::chat_ops::agenda::{Inbox, Notification, Target, View};

    fn notice(channel: Option<&str>, server: Option<&str>) -> Notification {
        Notification {
            id: "n".into(),
            sequence: 1,
            title: String::new(),
            body: String::new(),
            read_at: None,
            created_at: None,
            source: None,
            target: Some(Box::new(Target {
                kind: "event".into(),
                channel_id: channel.map(Into::into),
                event_id: Some("e".into()),
                server_name: None,
                invite_code: None,
                invited_by_name: None,
                server_id: server.map(Into::into),
                server_index: None,
            })),
            channel_index: None,
        }
    }

    #[test]
    fn notices_learn_where_their_channel_and_server_stand() {
        let ids = ["c1".to_string(), "c2".to_string()];
        let servers = ["s1".to_string(), "s2".to_string()];
        let mut view = View::Inbox(Inbox {
            items: vec![
                notice(Some("c2"), Some("s2")),
                notice(Some("gone"), Some("elsewhere")),
                notice(None, None),
            ],
            unread_count: 0,
            next_before_sequence: None,
        });
        place_rows(&mut view, &ids, &servers, None);
        let View::Inbox(page) = &view else {
            unreachable!()
        };
        let placed: Vec<_> = page
            .items
            .iter()
            .map(|n| (n.channel_index, n.target.as_ref().unwrap().server_index))
            .collect();
        assert_eq!(placed, [(Some(1), Some(1)), (None, None), (None, None)]);
        let mut one = View::Notification(Box::new(notice(Some("c1"), Some("s1"))));
        place_rows(&mut one, &ids, &servers, None);
        let View::Notification(n) = &one else {
            unreachable!()
        };
        assert_eq!(n.channel_index, Some(0));
        assert_eq!(n.target.as_ref().unwrap().server_index, Some(0));
    }

    #[test]
    fn a_heard_scheduled_row_is_placed_like_a_read_one() {
        use stellarr_client::chat_ops::agenda::{Destination, Scheduled};
        let mut row = Scheduled {
            reply_to_message_id: None,
            attachments: vec![],
            failure: None,
            id: "m".into(),
            content: None,
            send_at: "2026-12-01T09:00:00Z".into(),
            state: "pending".into(),
            target: Destination {
                kind: "channel".into(),
                channel_name: None,
                server_name: None,
                conversation_id: None,
                channel_id: Some("c1".into()),
                server_id: Some("s1".into()),
                elsewhere: true,
                channel_index: None,
            },
        };
        let (here, ids) = ("s1".to_string(), ["c0".to_string(), "c1".to_string()]);
        super::place_scheduled(&mut row, &ids, Some(&here));
        assert_eq!(
            (row.target.elsewhere, row.target.channel_index),
            (false, Some(1))
        );
        super::place_scheduled(&mut row, &ids, Some(&"s2".to_string()));
        assert_eq!(
            (row.target.elsewhere, row.target.channel_index),
            (true, None)
        );
    }

    #[test]
    fn scheduled_rows_know_another_server() {
        use stellarr_client::chat_ops::agenda::{Destination, Scheduled};
        let row = |server: Option<&str>| Scheduled {
            reply_to_message_id: None,
            attachments: vec![],
            failure: None,
            id: "m".into(),
            content: Some("Hi".into()),
            send_at: "2026-12-01T09:00:00Z".into(),
            state: "pending".into(),
            target: Destination {
                kind: "channel".into(),
                channel_name: Some("general".into()),
                server_name: Some("Second".into()),
                conversation_id: None,
                channel_id: Some("c1".into()),
                server_id: server.map(Into::into),
                elsewhere: false,
                channel_index: None,
            },
        };
        let here = "s1".to_string();
        let mut view = View::AccountQueue(vec![row(Some("s1")), row(Some("s2")), row(None)]);
        let ids = ["c0".to_string(), "c1".to_string()];
        place_rows(&mut view, &ids, &[], Some(&here));
        let View::AccountQueue(rows) = &view else {
            unreachable!()
        };
        let away: Vec<bool> = rows.iter().map(|r| r.target.elsewhere).collect();
        assert_eq!(away, [false, true, false]);
        // Only a channel on the server on screen has a place in its list.
        let index: Vec<_> = rows.iter().map(|r| r.target.channel_index).collect();
        assert_eq!(index, [Some(1), None, Some(1)]);
    }
}
