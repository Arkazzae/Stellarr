//! Native text chat. One worker owns the session, socket and transcript.
//! UI calls never block on a queue, network request or disk operation.
pub mod age;
pub mod attention;
mod auth;
pub mod awake;
#[cfg(target_os = "macos")]
pub use auth::passkey::let_security_keys_go;
pub use auth::{Access, Enroll, Enrollment, Qr, Recovery, Someone, Way, WayKind};
pub mod badge;
mod beside;
pub mod chat_ops;
#[cfg(windows)]
pub mod cover;
#[cfg(target_os = "macos")]
pub mod display;
#[cfg(target_os = "macos")]
pub mod dock;
pub mod drafts;
#[cfg(target_os = "linux")]
pub mod drops;
mod e2ee;
pub use e2ee::keep_on_device;
pub mod encryption;
pub mod entry;
pub mod gifs;
mod http;
pub use http::BAD_ORIGIN;
pub mod images;
pub mod journal;
mod kept;
pub use kept::{keeps_session, last_instance};
pub mod keyboard;
pub mod language;
pub mod layout;
pub mod live;
pub mod mascot;
pub mod media;
#[cfg(target_os = "macos")]
pub mod menu;
pub mod recent_reactions;
pub mod social;
mod socket;
pub mod system;
pub mod translation;
pub mod trust;
pub mod voice;
pub mod window;
mod worker;

use serde::Deserialize;
use std::{
    future::Future,
    panic::AssertUnwindSafe,
    path::PathBuf,
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
pub use stellarr_cache::{Message, Playing, Quote, Reaction};
use tokio::sync::mpsc;

/// Reads a test fixture written in the API's JSON shape.
#[cfg(feature = "fixtures")]
pub fn from_json<T: serde::de::DeserializeOwned>(json: &str) -> T {
    serde_json::from_str(json).expect("fixture JSON")
}

pub struct Credentials {
    pub origin: String,
    pub username: String,
    pub password: String,
    pub server_id: Option<String>,
    /// Opt in to a local plaintext transcript. Credentials are never stored.
    pub cache_dir: Option<PathBuf>,
}

#[derive(Debug)]
pub struct NavigationContext {
    pub server: ServerInfo,
    pub members: Vec<Member>,
    pub permissions: Vec<String>,
    pub voice: std::collections::HashMap<String, Vec<voice::Member>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerInfo {
    pub id: String,
    pub name: String,
    pub icon_url: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Channel {
    pub id: String,
    pub name: String,
}

/// Installed identities, independent of channel commands and member roles.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RosterBot {
    pub author_id: String,
    pub name: String,
    pub slug: String,
    pub online: bool,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Member {
    #[serde(default)]
    pub username: String,
    pub id: String,
    pub display_name: String,
    pub presence: String,
    pub avatar_url: Option<String>,
    pub banner_url: Option<String>,
    pub custom_status: Option<String>,
    pub pronouns: Option<String>,
    pub bio: Option<String>,
}

pub fn account_url(input: &str, path: &str) -> ResultWire<String> {
    if !matches!(path, "/register" | "/login" | "/forgot-password") {
        return Err(INVALID);
    }
    Ok(format!("{}{path}", http::origin(input)?))
}

pub const HEART: &str = "❤️";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Compose {
    Post,
    Reply(String),
    Edit(String),
}

pub enum Command {
    /// Count again what the app's icon shows.
    Badge,
    Refresh(Vec<live::Read>),
    Language(Option<language::Locale>),
    /// Saves whether messages are translated and into which language;
    /// `translation::Update::Saved` answers.
    Translation(translation::Choice),
    /// Saves the theme without a dialog; `Event::Appearance` answers.
    Appearance(Box<chat_ops::appearance::Change>),
    Enroll(Enroll),
    Photo(images::Photo),
    Social(social::Op),
    /// Gives up the save of this file. `Event::Saving` answers once it is.
    StopSave(String),
    MarkDirect(String),
    Verify(usize, String),
    SendEmail(usize),
    Chat(String, chat_ops::Op),
    /// Read-only channel panel request. None loads one older transcript page.
    Lookup(String, u64, Option<chat_ops::Op>),
    Server(String),
    Read(String),
    /// Reads a channel's threads again, after a change only the server knows
    /// the outcome of. Answered with `Event::Threads`.
    Threads(String),
    /// Marks any text channel of this server read, as the rail's menu does.
    MarkRead(String),
    Typing(String, std::time::Instant),
    /// The account's own availability: `online`, `idle`, `dnd` or `offline`,
    /// which others see as signed off.
    Presence(String),
    /// The account's status line; an empty one clears it. Answered with
    /// [Event::CustomStatus] once saved.
    CustomStatus(String),
    Delete(String, String),
    Like(String, String, bool),
    Compose {
        channel_id: String,
        content: String,
        client_message_id: String,
        mode: Compose,
        /// Uploaded chips that go with a post or a reply.
        attachments: Vec<String>,
    },
    Select(String),
    Older(String),
    Send {
        channel_id: String,
        content: String,
        client_message_id: String,
    },
    /// Opens the app again after `Event::Stopped`.
    Reload,
    Logout,
}

/// Why a signed-in app is not on screen, as the web's gate tells it apart
/// (state/SessionProvider.tsx, pages/HomePage.tsx).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    /// This computer has no network. The app opens by itself once it has.
    Offline,
    /// The server gave no answer.
    Unreachable,
    /// The server answered that it could not.
    Broken,
    Missing,
    Rejected,
    Limited,
    Unreadable,
    /// Something of the app's own, in the worker's words.
    Failed(&'static str),
    /// The account is shut out of the server: all that is left is signing out.
    Shut(Shut),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shut {
    /// The server says so when the app opens.
    Access,
    Kicked,
    Banned,
}

#[derive(Debug)]
pub enum Event {
    Gif(gifs::Update),
    /// The server turned out to be older than the app expects, or no longer
    /// is. Nothing comes of one that is new enough or does not say.
    ServerAge(age::Age),
    Alerts(attention::Settings),
    /// The signed-in account as the server has it, read at connect.
    Account(Box<chat_ops::admin::Account>),
    Post(attention::Post),
    /// An inbox entry was added, read or deleted, on any server.
    Entry(attention::Entry),
    /// What the app's icon counts.
    Badge(badge::Badge),
    RosterBots(Vec<RosterBot>),
    Changed(live::Changes),
    /// One of the author's scheduled messages, in the order the hub sent it.
    Scheduled(live::Queued),
    /// An event, the reader's place in it or the end of a command the reader
    /// gave, in the order the hub sent it.
    Heard(live::Heard),
    Refreshed(Box<(live::Read, ResultWire<live::Page>)>),
    Typing(Typing),
    Language(
        Option<language::Locale>,
        Result<Option<language::Locale>, &'static str>,
    ),
    /// Messages in the reader's language.
    Translation(translation::Update),
    /// How the oldest `Command::Appearance` not answered yet went.
    Appearance(ResultWire<()>),
    Recovery(Recovery),
    /// The owner's account and first server exist; the first invite is being
    /// made.
    Founding,
    /// That invite's link, when one could be made; the worker waits for
    /// Enroll::Acknowledge.
    Founded(Option<String>),
    Enrollment(Enrollment),
    /// A change has no more steps for the person: it was given up, or goes
    /// through on the proof it was given.
    EnrollmentCancelled,
    /// A change in the security settings needs the account's password; the
    /// text says why it is asked again. Answered with `Enroll::Password`.
    PasswordProof(Option<&'static str>),
    /// A change needs a fresh sign-in, and the account has neither a password
    /// nor a second step: the names of the providers it can sign in again
    /// with, as web ProviderConfirmStep lists them. Answered with
    /// `Enroll::Provider` or `Enroll::Cancel`.
    ProviderProof(Vec<String>),
    ReducedMotion(bool),
    DeveloperMode(bool),
    Wallpaper(images::Wall),
    Photo(String, images::PhotoResult),
    Social(social::View),
    Direct(social::Message),
    EmojiImages(images::emoji::Catalog),
    Image(String, u32, u32, Vec<u8>),
    /// Where the scene names the message pictures it wants to show, by their
    /// paths, and the sounds whose waveforms it draws, by their ids; and where
    /// it asks for the faces it draws larger than the lists do. Last, where it
    /// names the messages whose video plays.
    Wants(images::Wants, images::Wants, images::Faces, Playing),
    /// A face it asked for: its path, its side in pixels and its RGBA.
    Face(String, u32, Vec<u8>),
    /// A picture it named; none when it cannot be read.
    Still(String, Option<images::Picture>),
    /// A sound it named, measured; none when it cannot be.
    Wave(String, Option<media::Wave>),
    /// The address to open in the system browser: a provider's sign-in that
    /// comes back to the desktop approval page.
    Browser(String),
    Challenge(Vec<Way>),
    ChallengeWithKey(Vec<Way>),
    /// The step may remember this device for `days`, as the web's box offers;
    /// `known` when the instance already remembers it and the step can be
    /// answered with `Enroll::Trusted`. Sent after the step's ways or its
    /// first `Enrollment::Choose`.
    TrustedDevice {
        days: u32,
        known: bool,
    },
    /// Whom the second step of a sign-in is for. Sent after its ways.
    Asked(Someone),
    /// A code was mailed, or was asked for too soon after the last one;
    /// `wait` seconds until another may be.
    MailCode {
        sent: bool,
        wait: u32,
    },
    ChallengeMessage(&'static str),
    Chat(String, chat_ops::ResultView),
    /// How the saving of a message's file goes on, by the file's id.
    Saving(String, chat_ops::saves::Step),
    Lookup(String, u64, chat_ops::ResultView),
    /// Every thread of a channel, the one last answered first.
    Threads(String, Vec<chat_ops::Thread>),
    /// What happened to a channel's threads, in any channel of the server.
    ThreadChanged(String, chat_ops::ThreadChange),
    /// What runs on the server's voice channels, all of them.
    Running(chat_ops::activities::Running),
    /// What one voice channel's activity is now, or that it has none.
    RunningChanged(String, Option<chat_ops::activities::Live>),
    ThreadMetadata(String, String),
    Voice(voice::Update),
    Bootstrap {
        layout: Arc<chat_ops::admin::order::Layout>,
        voice: Box<voice::Controller>,
        server: ServerInfo,
        me: String,
        channels: Vec<Channel>,
        me_id: String,
        servers: Vec<ServerInfo>,
        details: Vec<(String, String)>,
        members: Vec<Member>,
        permissions: Vec<String>,
    },
    /// Fresh display order. Commands still address channels by their IDs.
    ChannelLayout {
        layout: Arc<chat_ops::admin::order::Layout>,
        context: Option<Box<NavigationContext>>,
    },
    /// The rooms still sure to be the viewer's while what they see changed
    /// and the server cannot be asked. The next `ChannelLayout` ends it.
    Withheld(Arc<chat_ops::admin::order::Layout>),
    ServerUpdated(ServerInfo),
    /// The account's servers in their order, once one was added, went or
    /// looks different. The open one is always among them.
    Servers(Vec<ServerInfo>),
    SwitchFailed,
    Presence(String, String),
    /// The account's own status line as the server keeps it now.
    CustomStatus(String),
    Profile(Member),
    Removed(String),
    Unread(String, u32),
    Read(String),
    Snapshot {
        channel_id: String,
        messages: Vec<Arc<Message>>,
        has_older: bool,
        /// The first loaded message after the channel's read mark, or after
        /// the session started for a channel never read. The unread line
        /// goes at or after it.
        unread_from: Option<String>,
    },
    /// How the connection goes. "Opening" when the app is about to be read
    /// from its start, before the `Bootstrap` or `Stopped` it leads to.
    Status(&'static str),
    Error(&'static str),
    Ended(&'static str),
    /// The app cannot be shown, though its session lasts. The worker waits
    /// for `Command::Reload` or `Command::Logout`.
    Stopped(Stop),
    /// The session ended on a certificate the person has not trusted, or on
    /// one that differs from the certificate trusted for that address.
    Certificate(trust::Refusal),
    Sent(String),
    SendFailed(String, &'static str),
}

pub fn new_message_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

pub struct Client {
    commands: mpsc::Sender<Command>,
    events: std::sync::Mutex<mpsc::Receiver<Event>>,
    /// Set when the worker stopped on a panic, until the UI has been told.
    failed: Arc<AtomicBool>,
}

/// What the worker's thread runs to the end: one session.
type Work<'a> = Pin<Box<dyn Future<Output = ResultWire<()>> + 'a>>;

struct Output {
    events: mpsc::Sender<Event>,
    wake: Box<dyn Fn() + Send>,
}

impl Output {
    async fn emit(&self, event: Event) {
        if self.events.send(event).await.is_ok() {
            (self.wake)()
        }
    }
}

impl Client {
    pub fn start(
        credentials: Credentials,
        wake: impl Fn() + Send + 'static,
    ) -> Result<Self, &'static str> {
        Self::connect(credentials, Access::Password, wake)
    }

    pub fn connect(
        credentials: Credentials,
        access: Access,
        wake: impl Fn() + Send + 'static,
    ) -> Result<Self, &'static str> {
        Self::connect_kept(credentials, access, false, wake)
    }

    /// As `connect`, with the web's "keep me signed in": `keep` seals the
    /// session on this device after it signs in, so `Access::Restore` signs
    /// in with it on the next run. Without it any session kept for the
    /// instance is deleted.
    pub fn connect_kept(
        credentials: Credentials,
        access: Access,
        keep: bool,
        wake: impl Fn() + Send + 'static,
    ) -> Result<Self, &'static str> {
        let origin = http::origin(&credentials.origin).unwrap_or_default();
        trust::forget(&origin);
        Self::launch(origin, wake, move |rx, out| {
            Box::pin(worker::run(credentials, access, keep, rx, out))
        })
    }

    /// Runs `job` on the worker's own thread. A panic there ends the job
    /// but not the app: the queue closes, the UI is woken, and `try_recv`
    /// reports `FAILED` once the events before it are read. A job that
    /// fails on a refused certificate of `origin` names the certificate.
    fn launch<J>(
        origin: String,
        wake: impl Fn() + Send + 'static,
        job: J,
    ) -> Result<Self, &'static str>
    where
        J: for<'a> FnOnce(mpsc::Receiver<Command>, &'a Output) -> Work<'a> + Send + 'static,
    {
        let (commands, rx) = mpsc::channel(16);
        let (tx, events) = mpsc::channel(16);
        let failed = Arc::new(AtomicBool::new(false));
        let crashed = failed.clone();
        std::thread::Builder::new()
            .name("stellarr-chat".into())
            .spawn(move || {
                let out = Output {
                    events: tx,
                    wake: Box::new(wake),
                };
                let finished = std::panic::catch_unwind(AssertUnwindSafe(|| {
                    let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                    else {
                        let _ = out
                            .events
                            .try_send(Event::Ended("Nie udało się uruchomić sieci."));
                        (out.wake)();
                        return;
                    };
                    runtime.block_on(async {
                        tokio::select! {
                            _ = out.events.closed() => {},
                            result = job(rx, &out) => if let Err(error) = result {
                                out.emit(trust::ending(&origin, error)).await;
                            }
                        }
                    });
                    runtime.shutdown_background();
                }));
                if finished.is_err() {
                    // The queue closes before the wake, so the UI finds it
                    // closed; the queue may be full, so no event is sent.
                    let Output { events, wake } = out;
                    crashed.store(true, Ordering::Release);
                    drop(events);
                    wake();
                }
            })
            .map_err(|_| "Nie udało się uruchomić czatu.")?;
        Ok(Self {
            commands,
            events: std::sync::Mutex::new(events),
            failed,
        })
    }
    pub fn try_recv(&self) -> Option<Event> {
        let mut events = self.events.try_lock().ok()?;
        match events.try_recv() {
            Ok(event) => Some(event),
            // A worker that ended on its own closes the queue too; only a
            // panic is news, and only once.
            Err(mpsc::error::TryRecvError::Disconnected)
                if self.failed.swap(false, Ordering::AcqRel) =>
            {
                Some(Event::Ended(FAILED))
            }
            Err(_) => None,
        }
    }
    pub fn command(&self, command: Command) -> bool {
        self.commands.try_send(command).is_ok()
    }
}

type ResultWire<T> = Result<T, &'static str>;
const SESSION: &str = "Sesja wygasła. Zaloguj się ponownie, aby kontynuować.";
pub const ACCESS: &str = "Zmienił się dostęp do kanału. Zaloguj się ponownie.";
/// The server would not do what it was asked, and said no more.
pub const REFUSED: &str = "Serwer odrzucił żądanie.";
/// No answer from the server: the account screens offer to try again.
pub const NETWORK: &str = "Brak połączenia z serwerem.";
/// The worker stopped on an error in the app itself, and the session with
/// it: the account screens offer to connect again.
pub const FAILED: &str = "Połączenie przerwał błąd aplikacji.";
/// The instance talks only to a newer app.
pub const OUTDATED: &str = "Wymagana aktualizacja aplikacji.";
pub const INVALID: &str = "Nieprawidłowa odpowiedź serwera.";
/// The server took this account out while the app was open.
const KICKED: &str = "Konto wyrzucono z serwera.";
const BANNED: &str = "Konto zbanowano na serwerze.";
/// What only the reading of the app from its start tells apart.
pub const BROKEN: &str = "Serwer nie wykonał żądania.";
const MISSING: &str = "Serwer nie ma tego, o co proszono.";
const REJECTED: &str = "Serwer odrzucił dane.";
pub const LIMITED: &str = "Zbyt wiele żądań. Spróbuj ponownie później.";
/// How signing out went. These end the session and are said on the form.
pub const SIGNED_OUT: &str = "Wylogowano.";
const SIGNED_OUT_KEPT: &str = "Wylogowano. Nie usunięto lokalnej historii.";
const SIGNED_OUT_HERE: &str = "Wylogowano lokalnie. Serwer nie potwierdził wylogowania.";
const SIGN_OUT_FAILED: &str = "Sesja może trwać. Lokalna historia pozostała.";

/// A transient channel notice. Expiry is monotonic once received.
#[derive(Debug)]
pub struct Typing {
    pub channel_id: String,
    pub user_id: String,
    pub display_name: String,
    pub until: std::time::Instant,
}

#[cfg(test)]
mod lifecycle_tests {
    use super::*;
    use std::{sync::mpsc as std_mpsc, time::Duration};

    fn woken() -> (impl Fn() + Send + 'static, std_mpsc::Receiver<()>) {
        let (tx, rx) = std_mpsc::channel();
        (
            move || {
                let _ = tx.send(());
            },
            rx,
        )
    }

    #[test]
    fn a_worker_that_panics_tells_the_ui_once_after_its_events() {
        let (wake, woke) = woken();
        let client = Client::launch(String::new(), wake, |_, out| {
            Box::pin(async move {
                out.emit(Event::Status("Connecting")).await;
                if std::hint::black_box(true) {
                    panic!("a worker test panic");
                }
                Ok(())
            })
        })
        .unwrap();
        // One wake for the status, one for the panic.
        for _ in 0..2 {
            woke.recv_timeout(Duration::from_secs(10)).unwrap();
        }
        assert!(matches!(
            client.try_recv(),
            Some(Event::Status("Connecting"))
        ));
        assert!(matches!(client.try_recv(), Some(Event::Ended(FAILED))));
        assert!(client.try_recv().is_none());
        assert!(!client.command(Command::Logout));
    }

    #[test]
    fn a_worker_that_ends_on_its_own_is_no_failure() {
        let (wake, _woke) = woken();
        let client =
            Client::launch(String::new(), wake, |_, _| Box::pin(async { Ok(()) })).unwrap();
        let start = std::time::Instant::now();
        while !client.commands.is_closed() {
            assert!(start.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(client.try_recv().is_none());
    }
}
