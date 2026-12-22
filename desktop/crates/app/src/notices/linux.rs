//! One thread and one connection talk to the notification service, started
//! with the first notice: many desktops take a program's notifications down
//! with the connection that raised them, and a service that stalls holds up
//! this queue instead of a thread for each.
use super::*;
use async_channel::{Receiver, Sender};
use futures_lite::{StreamExt, future};
use std::{
    collections::HashMap,
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use stellarr_client::tr;
use zbus::{Message, Proxy, connection::Builder, proxy::SignalStream, zvariant::Value};

const SERVICE: &str = "org.freedesktop.Notifications";

enum Order {
    Show {
        notice: Notice,
        /// The click's name, for the desktops that draw it as a button.
        open: &'static str,
        withdrawn: Arc<AtomicBool>,
        reply: Reply,
    },
    /// Something was withdrawn.
    Close,
    Probe(Answer),
    Count(u32),
    Settle(mpsc::SyncSender<()>),
}
static QUEUE: OnceLock<Option<Sender<Order>>> = OnceLock::new();
fn start() -> Option<Sender<Order>> {
    let (tx, rx) = async_channel::unbounded();
    std::thread::Builder::new()
        .name("desktop-notice".into())
        .spawn(move || pollster::block_on(serve(rx)))
        .ok()?;
    Some(tx)
}
fn order(order: Order) -> bool {
    let queue = QUEUE.get_or_init(start);
    queue.as_ref().is_some_and(|q| q.try_send(order).is_ok())
}

/// Letting go of it withdraws the notification, also one still waiting.
pub(super) struct Handle(Arc<AtomicBool>);
impl Drop for Handle {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
        order(Order::Close);
    }
}
pub(super) fn show(notice: Notice, reply: Reply) -> Option<Handle> {
    let withdrawn = Arc::new(AtomicBool::new(false));
    order(Order::Show {
        notice,
        open: tr!("Otwórz", "Open", "Öffnen"),
        withdrawn: withdrawn.clone(),
        reply,
    })
    .then_some(Handle(withdrawn))
}
/// Asks the session bus whether a notification service answers.
pub(super) fn probe(answer: Answer) {
    order(Order::Probe(answer));
}
/// The launcher's count. The docks that show one (KDE Plasma's, Ubuntu's and
/// Dash to Dock's among them) listen for it on the session bus and forget it
/// with the connection it came from.
pub(super) fn count(_: &winit::window::Window, unread: u32) {
    order(Order::Count(unread));
}
pub(super) fn settle(patience: Duration) {
    let (done, wait) = mpsc::sync_channel(1);
    if let Some(Some(queue)) = QUEUE.get()
        && queue.try_send(Order::Settle(done)).is_ok()
    {
        let _ = wait.recv_timeout(patience);
    }
}

async fn serve(orders: Receiver<Order>) {
    enum Step {
        Order(Order),
        Signal(Option<Message>),
        Over,
    }
    let mut desk: Option<Desk> = None;
    loop {
        let next = async { orders.recv().await.map_or(Step::Over, Step::Order) };
        let step = match &mut desk {
            // Signals first: they end with the connection, and an order must
            // not go out on a dead one.
            Some(desk) => future::or(async { Step::Signal(desk.signals.next().await) }, next).await,
            None => next.await,
        };
        match step {
            Step::Over => return,
            Step::Signal(None) => desk = None,
            Step::Signal(Some(message)) => {
                if let Some(desk) = &mut desk {
                    desk.hear(&message)
                }
            }
            Step::Order(order) => take(&mut desk, order).await,
        }
    }
}
async fn take(desk: &mut Option<Desk>, order: Order) {
    match order {
        Order::Close => {
            if let Some(desk) = desk {
                desk.sweep().await
            }
        }
        Order::Settle(done) => {
            let _ = done.try_send(());
        }
        Order::Count(unread) => {
            if let Some(desk) = open(desk).await {
                let _ = desk.count(unread).await;
            }
        }
        Order::Probe(answer) => {
            let there = match open(desk).await {
                Some(desk) => desk.capabilities().await.is_some(),
                None => false,
            };
            answer.send(if there {
                Popups::Ready
            } else {
                Popups::Missing
            })
        }
        Order::Show {
            notice,
            open: label,
            withdrawn,
            reply,
        } => {
            if withdrawn.load(Ordering::Relaxed) {
                return;
            }
            let id = match open(desk).await {
                Some(desk) => desk.show(&notice, label).await.ok().map(|id| (desk, id)),
                None => None,
            };
            match id {
                Some((desk, id)) => desk.shown.push(Shown {
                    id,
                    withdrawn,
                    reply,
                }),
                None => reply.send(Fate::Failed),
            }
        }
    }
}
/// The connection, made when it is first needed and again after it was lost.
async fn open(desk: &mut Option<Desk>) -> Option<&mut Desk> {
    if desk.is_none() {
        *desk = Desk::open().await.ok();
    }
    desk.as_mut()
}

struct Shown {
    id: u32,
    withdrawn: Arc<AtomicBool>,
    reply: Reply,
}
struct Desk {
    service: Proxy<'static>,
    signals: SignalStream<'static>,
    shown: Vec<Shown>,
}
impl Desk {
    async fn open() -> zbus::Result<Self> {
        let bus = Builder::session()?
            .method_timeout(Duration::from_secs(3))
            .build()
            .await?;
        let service = Proxy::new(&bus, SERVICE, "/org/freedesktop/Notifications", SERVICE).await?;
        Ok(Self {
            signals: service.receive_all_signals().await?,
            service,
            shown: Vec::new(),
        })
    }
    async fn capabilities(&self) -> Option<Vec<String>> {
        self.service.call("GetCapabilities", &()).await.ok()
    }
    async fn count(&self, unread: u32) -> zbus::Result<()> {
        let app = format!("application://{}.desktop", crate::instance::NAME);
        let entry = HashMap::from([
            ("count", Value::from(i64::from(unread))),
            ("count-visible", Value::from(unread > 0)),
        ]);
        let bus = self.service.connection();
        bus.emit_signal(
            None::<&str>,
            "/com/canonical/unity/launcherentry/stellarr",
            "com.canonical.Unity.LauncherEntry",
            "Update",
            &(app, entry),
        )
        .await
    }
    async fn show(&self, notice: &Notice, open: &str) -> zbus::Result<u32> {
        // Asked each time: another service may have taken over since.
        let can = self.capabilities().await;
        let can = |what: &str| can.as_ref().is_none_or(|c| c.iter().any(|c| c == what));
        let body = if can("body-markup") {
            escaped(&notice.words.body)
        } else {
            notice.words.body.clone()
        };
        let actions = if can("actions") {
            vec!["default", open]
        } else {
            vec![]
        };
        let hints = HashMap::from([
            // The app plays its own sounds, by its own preferences.
            ("suppress-sound", Value::Bool(true)),
            ("desktop-entry", Value::from(crate::instance::NAME)),
        ]);
        // How long a message stays is the desktop's to say.
        let expires = if notice.stays { 0i32 } else { -1 };
        self.service
            .call(
                "Notify",
                &(
                    "Stellarr",
                    0u32,
                    "",
                    notice.words.title.as_str(),
                    body,
                    actions,
                    hints,
                    expires,
                ),
            )
            .await
    }
    /// A click or a closed notification. Never another action's name, and
    /// never the number of a notification that is not ours.
    fn hear(&mut self, message: &Message) {
        let header = message.header();
        let body = message.body();
        let (id, fate) = match header.member().map(|m| m.as_str()) {
            Some("ActionInvoked") => match body.deserialize::<(u32, String)>() {
                Ok((id, key)) if key == "default" => (id, Fate::Opened),
                _ => return,
            },
            Some("NotificationClosed") => match body.deserialize::<(u32, u32)>() {
                Ok((id, _)) => (id, Fate::Gone),
                _ => return,
            },
            _ => return,
        };
        self.shown.retain(|shown| {
            if shown.id == id {
                shown.reply.send(fate);
            }
            shown.id != id || fate == Fate::Opened
        });
    }
    /// Takes down what was withdrawn.
    async fn sweep(&mut self) {
        let mut up = Vec::with_capacity(self.shown.len());
        for shown in std::mem::take(&mut self.shown) {
            if shown.withdrawn.load(Ordering::Relaxed) {
                let _: zbus::Result<()> =
                    self.service.call("CloseNotification", &(shown.id,)).await;
            } else {
                up.push(shown)
            }
        }
        self.shown = up;
    }
}
/// A service with body markup reads the body as a small XML, where a
/// person's `<b>` would be drawn and an open tag could empty the whole text.
fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use zbus::zvariant::OwnedValue;

    #[derive(Debug, PartialEq)]
    enum Heard {
        /// Title, body, actions, how long it stays.
        Notify(String, String, Vec<String>, i32),
        Close(u32),
    }
    /// A desktop's notification service.
    struct Service(mpsc::Sender<Heard>, &'static [&'static str]);
    #[zbus::interface(name = "org.freedesktop.Notifications")]
    impl Service {
        fn get_capabilities(&self) -> Vec<String> {
            self.1.iter().map(|c| c.to_string()).collect()
        }
        #[allow(clippy::too_many_arguments)]
        fn notify(
            &self,
            _app: String,
            replaces: u32,
            _icon: String,
            title: String,
            body: String,
            actions: Vec<String>,
            hints: HashMap<String, OwnedValue>,
            expires: i32,
        ) -> u32 {
            assert_eq!(replaces, 0);
            assert_eq!(
                hints["desktop-entry"].downcast_ref::<&str>().unwrap(),
                crate::instance::NAME
            );
            let id = 40 + title.len() as u32;
            let _ = self.0.send(Heard::Notify(title, body, actions, expires));
            id
        }
        fn close_notification(&self, id: u32) {
            let _ = self.0.send(Heard::Close(id));
        }
    }
    fn service(can: &'static [&'static str]) -> (zbus::Connection, mpsc::Receiver<Heard>) {
        let (tx, rx) = mpsc::channel();
        let bus = pollster::block_on(async {
            Builder::session()?
                .serve_at("/org/freedesktop/Notifications", Service(tx, can))?
                .name(SERVICE)?
                .build()
                .await
        });
        (bus.unwrap(), rx)
    }
    fn post(title: &str, body: &str, stays: bool) -> (Handle, mpsc::Receiver<Fate>) {
        let (sender, fate) = mpsc::sync_channel(1);
        let words = Words {
            title: title.into(),
            body: body.into(),
        };
        let wake: Wake = Arc::new(|| {});
        let handle = show(Notice { words, stays }, Reply { wake, sender });
        (handle.unwrap(), fate)
    }

    /// Runs the ignored tests here on a session bus made for them, so never
    /// on the bus of the person running the tests.
    #[test]
    fn the_desktop_hears_and_answers_over_a_real_bus() {
        let ran = std::process::Command::new("dbus-run-session")
            .arg("--")
            .arg(std::env::current_exe().unwrap())
            .args(["notices::platform::tests::", "--ignored"])
            .arg("--test-threads=1")
            .output();
        match ran {
            Ok(out) => {
                let said = String::from_utf8_lossy(&out.stdout);
                assert!(out.status.success(), "{said}");
                assert!(said.contains("2 passed"), "{said}");
            }
            Err(e) if std::env::var_os("CI").is_none() => eprintln!("skipped: {e}"),
            Err(e) => panic!("dbus-run-session: {e}"),
        }
    }

    #[test]
    #[ignore = "needs a session bus of its own, see above"]
    fn a_dock_hears_the_count() {
        let (tx, heard) = mpsc::channel();
        let (ready, listens) = mpsc::channel();
        std::thread::spawn(move || {
            pollster::block_on(async {
                let bus = Builder::session()?.build().await?;
                let rule = zbus::MatchRule::builder()
                    .msg_type(zbus::message::Type::Signal)
                    .interface("com.canonical.Unity.LauncherEntry")?
                    .member("Update")?
                    .build();
                let mut signals = zbus::MessageStream::for_match_rule(rule, &bus, None).await?;
                let _ = ready.send(());
                while let Some(signal) = signals.next().await {
                    let signal = signal?;
                    let body = signal.body();
                    let update: (String, HashMap<String, OwnedValue>) = body.deserialize()?;
                    let _ = tx.send(update);
                }
                zbus::Result::Ok(())
            })
            .unwrap()
        });
        let wait = Duration::from_secs(5);
        listens.recv_timeout(wait).unwrap();
        for (unread, shown) in [(7, true), (0, false)] {
            order(Order::Count(unread));
            let (app, entry) = heard.recv_timeout(wait).unwrap();
            assert_eq!(app, "application://online.stellarr.Stellarr.desktop");
            assert_eq!(
                entry["count"].downcast_ref::<i64>().unwrap(),
                i64::from(unread)
            );
            assert_eq!(
                entry["count-visible"].downcast_ref::<bool>().unwrap(),
                shown
            );
        }
    }

    #[test]
    #[ignore = "needs a session bus of its own, see above"]
    fn a_desktop_hears_the_words_and_answers() {
        let wait = Duration::from_secs(5);
        let (bus, heard) = service(&["body", "body-markup", "actions"]);
        let signal = |name: &str, body: (u32, String)| {
            pollster::block_on(bus.emit_signal(
                None::<&str>,
                "/org/freedesktop/Notifications",
                SERVICE,
                name,
                &body,
            ))
            .unwrap()
        };
        let open: Vec<String> = ["default", "Otwórz"].map(String::from).into();
        let typed = "<b>1 & 2</b>";
        // A person's markup is text; the title is never read as markup.
        let (first, fate) = post(typed, typed, false);
        let told = Heard::Notify(
            typed.into(),
            "&lt;b&gt;1 &amp; 2&lt;/b&gt;".into(),
            open.clone(),
            -1,
        );
        assert_eq!(heard.recv_timeout(wait).unwrap(), told);
        // Another notification's click and another action are not ours.
        signal("ActionInvoked", (7, "default".into()));
        signal("ActionInvoked", (52, "other".into()));
        assert!(fate.recv_timeout(Duration::from_millis(300)).is_err());
        signal("ActionInvoked", (52, "default".into()));
        assert_eq!(fate.recv_timeout(wait).unwrap(), Fate::Opened);
        drop(first);
        assert_eq!(heard.recv_timeout(wait).unwrap(), Heard::Close(52));
        // A call stays until it is taken back.
        let (call, _fate) = post("Maja", "", true);
        let told = Heard::Notify("Maja".into(), String::new(), open, 0);
        assert_eq!(heard.recv_timeout(wait).unwrap(), told);
        drop(call);
        settle(wait);
        assert_eq!(heard.try_recv().unwrap(), Heard::Close(44));
        // Nothing to show it: that is an answer too.
        drop(bus);
        let (_lost, fate) = post("Maja", "", false);
        assert_eq!(fate.recv_timeout(wait).unwrap(), Fate::Failed);
        // A plain service comes up in its place.
        let (_bus, heard) = service(&["body"]);
        let (_plain, _fate) = post("Maja", typed, false);
        let told = Heard::Notify("Maja".into(), typed.into(), vec![], -1);
        assert_eq!(heard.recv_timeout(wait).unwrap(), told);
    }
}
