//! A Wayland desktop keeps the keyboard to itself: it lets a program hear
//! its own shortcuts and no other key, through the portal's GlobalShortcuts
//! (KDE, GNOME from 48, Hyprland). The desktop asks the person, decides on
//! the keys and keeps them from the program in front.
use super::{By, Tell, Told, look::stood_still};
use async_channel::{Receiver, Sender};
use futures_lite::{StreamExt, future};
use std::{
    collections::HashMap,
    time::{Duration, Instant, SystemTime},
};
use stellarr_client::voice::{
    keys::{Chord, TALK},
    outside::Way,
};
use zbus::{
    Connection, Message, Proxy,
    connection::Builder,
    zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Structure, Value},
};

const NAME: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const SHORTCUTS: &str = "org.freedesktop.portal.GlobalShortcuts";
const REQUEST: &str = "org.freedesktop.portal.Request";
const SESSION: &str = "org.freedesktop.portal.Session";
const REGISTRY: &str = "org.freedesktop.host.portal.Registry";

/// What the desktop keeps a shortcut under. They never change: it knows a
/// key given once by them, and in Hyprland's file the person writes them.
const IDS: [(usize, &str); 3] = [
    (0, "toggle-mute"),
    (1, "toggle-deafen"),
    (TALK, "push-to-talk"),
];
fn id(action: usize) -> Option<&'static str> {
    IDS.iter().find(|(a, _)| *a == action).map(|(_, id)| *id)
}
fn action(id: &str) -> Option<usize> {
    IDS.iter().find(|(_, i)| *i == id).map(|(a, _)| *a)
}

/// Whether there is a portal, which is asked what it can do. It may only be
/// starting.
pub(super) fn way() -> Way {
    let there = pollster::block_on(async {
        let bus = Builder::session()?
            .method_timeout(Duration::from_secs(30))
            .build()
            .await?;
        let portal = Proxy::new(&bus, NAME, PATH, "org.freedesktop.DBus.Properties").await?;
        let version: OwnedValue = portal.call("Get", &(SHORTCUTS, "version")).await?;
        zbus::Result::Ok(version)
    });
    there.map_or(Way::None, |_| Way::Desktop(vec![]))
}

/// A shortcut as the desktop is asked for it: its id, what it does in the
/// person's language, and the key they would like.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Asked {
    action: usize,
    words: &'static str,
    trigger: Option<String>,
}
enum Order {
    /// Has the desktop give keys to these, and with `listens` tell of them.
    Bind { keys: Vec<Asked>, listens: bool },
    /// Lets them go.
    Close,
}

/// The thread that talks to the portal.
pub(super) struct Desk {
    orders: Sender<Order>,
    /// The shortcuts it listens for.
    listens: Vec<(usize, Chord)>,
}
impl Desk {
    pub fn start(tell: Tell) -> Self {
        let (orders, taken) = async_channel::unbounded();
        // Without the thread orders go nowhere, and no key is heard.
        let _ = std::thread::Builder::new()
            .name("keys-portal".into())
            .spawn(move || pollster::block_on(serve(&taken, &tell)));
        Self {
            orders,
            listens: vec![],
        }
    }
    /// Listens for these from now on, and for no others.
    pub fn listen(&mut self, keys: Vec<(usize, Chord)>) {
        if keys != self.listens {
            self.bind(&keys, true);
            self.listens = keys;
        }
    }
    /// Has the desktop ask the person for these.
    pub fn ask(&mut self, keys: Vec<(usize, Chord)>, listens: bool) {
        self.bind(&keys, listens);
        self.listens = if listens { keys } else { vec![] };
    }
    fn bind(&self, keys: &[(usize, Chord)], listens: bool) {
        let asked = |(action, chord): &(usize, Chord)| Asked {
            action: *action,
            words: stellarr_demo::shortcut_name(*action),
            trigger: trigger(chord),
        };
        let order = if keys.is_empty() {
            Order::Close
        } else {
            Order::Bind {
                keys: keys.iter().map(asked).collect(),
                listens,
            }
        };
        let _ = self.orders.try_send(order);
    }
}

/// Follows the orders: each ends what the one before began.
async fn serve(orders: &Receiver<Order>, tell: &Tell) {
    let mut next = None;
    loop {
        let order = match next.take() {
            Some(order) => order,
            None => match orders.recv().await {
                Ok(order) => order,
                Err(_) => return,
            },
        };
        let Order::Bind { keys, listens } = order else {
            continue;
        };
        let work = async { Ok(session(&keys, listens, tell).await) };
        match future::or(async { Err(orders.recv().await) }, work).await {
            Err(Ok(order)) => next = Some(order),
            Err(Err(_)) => return,
            Ok(Ok(())) => {}
            // It said no, it does not know the app, or it cannot do this
            // after all.
            Ok(Err(_)) => tell(Told::Refused),
        }
    }
}

/// The talk key and the mutes that are down. They come up as this goes,
/// whatever ended the session.
struct Down<'a>(Vec<usize>, &'a Tell);
impl Down<'_> {
    fn change(&mut self, action: usize, down: bool) {
        if self.0.contains(&action) != down {
            if down {
                self.0.push(action)
            } else {
                self.0.retain(|a| *a != action)
            }
            (self.1)(Told::Key(action, down, By::Desktop))
        }
    }
    fn let_go(&mut self) {
        for action in std::mem::take(&mut self.0) {
            (self.1)(Told::Key(action, false, By::Desktop))
        }
    }
}
impl Drop for Down<'_> {
    fn drop(&mut self) {
        self.let_go()
    }
}

/// One session of the portal's: its connection is its own, so that nothing
/// is left of it at the desktop once it is over. Ends when the desktop ends
/// it, and without `listens` as soon as the keys are given.
async fn session(keys: &[Asked], listens: bool, tell: &Tell) -> zbus::Result<()> {
    let bus = Builder::session()?
        .method_timeout(Duration::from_secs(30))
        .build()
        .await?;
    // Tells whose the shortcuts are, before anything else is asked. Older
    // portals do not have this and go by the process.
    let registry = Proxy::new(&bus, NAME, PATH, REGISTRY).await?;
    let app = (crate::instance::NAME, HashMap::<&str, Value>::new());
    let _: zbus::Result<()> = registry.call("Register", &app).await;

    let portal = Proxy::new(&bus, NAME, PATH, SHORTCUTS).await?;
    let mut signals = portal.receive_all_signals().await?;
    let mut owners = portal.receive_owner_changed().await?;
    // The path is known beforehand, so that its end is not missed.
    let path = ObjectPath::try_from(handle(&bus, "session", "stellarr"))?;
    let over = Proxy::new(&bus, NAME, path.clone(), SESSION).await?;
    let mut over = over.receive_signal("Closed").await?;

    let begin = async {
        let options = HashMap::from([
            ("handle_token", Value::from("begin")),
            ("session_handle_token", Value::from("stellarr")),
        ]);
        let body = (options,);
        request(&bus, "begin", portal.call("CreateSession", &body)).await?;
        let asked: Vec<_> = keys
            .iter()
            .filter_map(|key| {
                let mut about = HashMap::from([("description", Value::from(key.words))]);
                if let Some(trigger) = &key.trigger {
                    about.insert("preferred_trigger", Value::from(trigger.as_str()));
                }
                Some((id(key.action)?, about))
            })
            .collect();
        let options = HashMap::from([("handle_token", Value::from("bind"))]);
        let body = (&path, asked, "", options);
        request(&bus, "bind", portal.call("BindShortcuts", &body)).await
    };
    // The person takes their time over the desktop's question; a portal that
    // is gone would never answer.
    let gone = async {
        future::or(async { drop(owners.next().await) }, async {
            drop(over.next().await)
        })
        .await;
        Err(zbus::Error::InterfaceNotFound)
    };
    let given = future::or(begin, gone).await?;
    let given = given.get("shortcuts").map(|all| labels(all));
    tell(Told::Way(Way::Desktop(given.unwrap_or_default())));
    if !listens {
        return Ok(());
    }

    enum Step {
        Signal(Option<Message>),
        Over,
        Tick,
    }
    let mut down = Down(vec![], tell);
    let mut seen = (Instant::now(), SystemTime::now());
    loop {
        let ends = future::or(
            async {
                owners.next().await;
                Step::Over
            },
            async {
                over.next().await;
                Step::Over
            },
        );
        let signal = async { Step::Signal(signals.next().await) };
        // While a key is down: the computer may sleep over its release.
        let tick = async {
            if down.0.is_empty() {
                future::pending::<()>().await
            }
            async_io::Timer::after(Duration::from_millis(250)).await;
            Step::Tick
        };
        let step = future::or(ends, future::or(signal, tick)).await;
        let now = (Instant::now(), SystemTime::now());
        if !down.0.is_empty() && stood_still(seen, now) {
            down.let_go()
        }
        seen = now;
        match step {
            Step::Over | Step::Signal(None) => return Ok(()),
            Step::Signal(Some(signal)) => match heard(&signal, &path) {
                Some(Heard::Key(action, is)) if keys.iter().any(|key| key.action == action) => {
                    down.change(action, is)
                }
                Some(Heard::Labels(labels)) => tell(Told::Way(Way::Desktop(labels))),
                _ => {}
            },
            Step::Tick => {}
        }
    }
}

/// Where the portal puts what it makes for this connection under a name.
fn handle(bus: &Connection, what: &str, token: &str) -> String {
    let name = bus.unique_name().map_or("", |name| name.as_str());
    let name = name.trim_start_matches(':').replace('.', "_");
    format!("{PATH}/{what}/{name}/{token}")
}
/// Makes the call and waits for the portal's answer to it, which comes by
/// itself, maybe after a question to the person.
async fn request(
    bus: &Connection,
    token: &str,
    call: impl Future<Output = zbus::Result<OwnedObjectPath>>,
) -> zbus::Result<HashMap<String, OwnedValue>> {
    let request = Proxy::new(bus, NAME, handle(bus, "request", token), REQUEST).await?;
    let mut answers = request.receive_signal("Response").await?;
    call.await?;
    let answer = answers.next().await.ok_or(zbus::Error::InvalidReply)?;
    let body = answer.body();
    let (code, results): (u32, HashMap<String, OwnedValue>) = body.deserialize()?;
    // 1 is the person's no, anything else a fault.
    if code == 0 {
        Ok(results)
    } else {
        Err(zbus::Error::Failure(format!("{token}: {code}")))
    }
}

#[derive(Debug, PartialEq)]
enum Heard {
    Key(usize, bool),
    /// What the desktop calls the keys now.
    Labels(Vec<(usize, String)>),
}
/// What a signal of the portal's says about this session.
fn heard(signal: &Message, session: &ObjectPath) -> Option<Heard> {
    let (header, body) = (signal.header(), signal.body());
    let said: Structure = body.deserialize().ok()?;
    let [Value::ObjectPath(of), about, ..] = said.fields() else {
        return None;
    };
    if of.as_str() != session.as_str() {
        return None;
    }
    let key = |down| match about {
        Value::Str(id) => Some(Heard::Key(action(id)?, down)),
        _ => None,
    };
    match header.member()?.as_str() {
        "Activated" => key(true),
        "Deactivated" => key(false),
        "ShortcutsChanged" => Some(Heard::Labels(labels(about))),
        _ => None,
    }
}
/// The keys of the shortcuts, `a(sa{sv})`, as the desktop calls them.
fn labels(shortcuts: &Value) -> Vec<(usize, String)> {
    let Value::Array(all) = shortcuts else {
        return vec![];
    };
    let one = |shortcut: &Value| {
        let Value::Structure(shortcut) = shortcut else {
            return None;
        };
        let [Value::Str(id), Value::Dict(about)] = shortcut.fields() else {
            return None;
        };
        let words = about.iter().find_map(|(name, words)| {
            let mut words = words;
            while let Value::Value(inner) = words {
                words = inner;
            }
            match (name, words) {
                (Value::Str(name), Value::Str(words)) => {
                    (name.as_str() == "trigger_description").then(|| words.to_string())
                }
                _ => None,
            }
        });
        Some((action(id)?, words.unwrap_or_default()))
    };
    all.inner().iter().filter_map(one).collect()
}

/// The key as the portal is asked for it: the modifiers' names, then xkb's
/// for the key. None for one that has no name there; the person then picks
/// one in the desktop's own question.
fn trigger(chord: &Chord) -> Option<String> {
    let code = chord.code.as_str();
    let letter = |name| code.strip_prefix(name).filter(|c| c.len() == 1);
    let key = if let Some(letter) = letter("Key").or(letter("Digit")) {
        letter.to_lowercase()
    } else if let Some(digit) = letter("Numpad") {
        format!("KP_{digit}")
    } else if code.starts_with('F') && code[1..].parse::<u8>().is_ok() {
        code.into()
    } else {
        let name = match code {
            "ArrowDown" => "Down",
            "ArrowLeft" => "Left",
            "ArrowRight" => "Right",
            "ArrowUp" => "Up",
            "Backquote" => "grave",
            "Backslash" => "backslash",
            "Backspace" => "BackSpace",
            "BracketLeft" => "bracketleft",
            "BracketRight" => "bracketright",
            "Comma" => "comma",
            "Enter" => "Return",
            "Equal" => "equal",
            "IntlBackslash" => "less",
            "Minus" => "minus",
            "NumpadAdd" => "KP_Add",
            "NumpadDecimal" => "KP_Decimal",
            "NumpadDivide" => "KP_Divide",
            "NumpadEnter" => "KP_Enter",
            "NumpadMultiply" => "KP_Multiply",
            "NumpadSubtract" => "KP_Subtract",
            "PageDown" => "Page_Down",
            "PageUp" => "Page_Up",
            "Period" => "period",
            "Quote" => "apostrophe",
            "Semicolon" => "semicolon",
            "Slash" => "slash",
            "Space" => "space",
            "Delete" | "End" | "Escape" | "Home" | "Insert" | "Pause" | "Tab" => code,
            _ => return None,
        };
        name.into()
    };
    let held = [
        (chord.ctrl, "CTRL+"),
        (chord.alt, "ALT+"),
        (chord.shift, "SHIFT+"),
        (chord.meta, "LOGO+"),
    ];
    let mut trigger: String = held.iter().filter(|(on, _)| *on).map(|(_, m)| *m).collect();
    trigger.push_str(&key);
    Some(trigger)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use zbus::{
        MessageStream,
        message::{Header, Type},
    };

    fn chord(code: &str, held: [bool; 4]) -> Chord {
        let [ctrl, alt, shift, meta] = held;
        Chord {
            code: code.into(),
            ctrl,
            alt,
            shift,
            meta,
        }
    }

    #[test]
    fn a_key_is_asked_for_by_the_name_the_portal_has_for_it() {
        for (code, held, asked) in [
            ("KeyM", [true, false, true, false], Some("CTRL+SHIFT+m")),
            ("F8", [false; 4], Some("F8")),
            ("Digit5", [false, true, false, true], Some("ALT+LOGO+5")),
            ("Numpad0", [false; 4], Some("KP_0")),
            ("Backquote", [false; 4], Some("grave")),
            ("Pause", [false; 4], Some("Pause")),
            ("MediaPlayPause", [false; 4], None),
        ] {
            assert_eq!(trigger(&chord(code, held)).as_deref(), asked, "{code}");
        }
        for (action, id) in IDS {
            assert_eq!(super::action(id), Some(action));
        }
    }

    /// Runs the ignored tests here on a session bus made for them, so never
    /// on the bus of the person running the tests.
    #[test]
    fn a_portal_gives_keys_over_a_real_bus() {
        let ran = std::process::Command::new("dbus-run-session")
            .arg("--")
            .arg(std::env::current_exe().unwrap())
            .args(["outside::portal::tests::", "--ignored"])
            .arg("--test-threads=1")
            .output();
        match ran {
            Ok(out) => {
                let said = String::from_utf8_lossy(&out.stdout);
                assert!(out.status.success(), "{said}");
                assert!(said.contains("1 passed"), "{said}");
            }
            Err(e) if std::env::var_os("CI").is_none() => eprintln!("skipped: {e}"),
            Err(e) => panic!("dbus-run-session: {e}"),
        }
    }

    /// What the made-up portal heard: the app's name, or the session and the
    /// shortcuts asked for, each with its key.
    #[derive(Debug, PartialEq)]
    enum Call {
        App(String),
        Bind(String, Vec<(String, String)>),
    }
    /// What the portal says to a request, which it names by its path.
    async fn answer(
        bus: &Connection,
        header: &Header<'_>,
        path: String,
        code: u32,
        results: HashMap<&str, Value<'_>>,
    ) {
        let path = ObjectPath::try_from(path).unwrap();
        bus.reply(header, &path).await.unwrap();
        let said = (code, results);
        let sent = bus.emit_signal(None::<&str>, &path, REQUEST, "Response", &said);
        sent.await.unwrap();
    }
    /// A portal that gives F9 for the first shortcut asked for and nothing
    /// for the others, and answers its second session with a no.
    fn portal() -> (Connection, mpsc::Receiver<Call>) {
        let (say, heard) = mpsc::channel();
        let bus = pollster::block_on(async { Builder::session()?.name(NAME)?.build().await });
        let bus = bus.unwrap();
        // Listens before anybody can call: a call nobody hears goes without
        // an answer.
        let (served, mut calls) = (bus.clone(), MessageStream::from(&bus));
        std::thread::spawn(move || {
            pollster::block_on(async {
                let bus = served;
                let mut sessions = 0u32;
                while let Some(Ok(call)) = calls.next().await {
                    let (header, body) = (call.header(), call.body());
                    if header.message_type() != Type::MethodCall {
                        continue;
                    }
                    let sender = header.sender().unwrap().as_str();
                    let sender = sender[1..].replace('.', "_");
                    let made = |what: &str, token: &str| format!("{PATH}/{what}/{sender}/{token}");
                    match header.member().map_or("", |m| m.as_str()) {
                        "Get" => bus.reply(&header, &Value::from(1u32)).await.unwrap(),
                        "Register" => {
                            let (app, _): (String, HashMap<String, OwnedValue>) =
                                body.deserialize().unwrap();
                            let _ = say.send(Call::App(app));
                            bus.reply(&header, &()).await.unwrap();
                        }
                        "CreateSession" => {
                            sessions += 1;
                            let session = made("session", "stellarr");
                            let results = HashMap::from([("session_handle", session.into())]);
                            let path = made("request", "begin");
                            answer(&bus, &header, path, 0, results).await;
                        }
                        "BindShortcuts" => {
                            type Asked = Vec<(String, HashMap<String, OwnedValue>)>;
                            let (session, asked, _, _): (
                                OwnedObjectPath,
                                Asked,
                                String,
                                HashMap<String, OwnedValue>,
                            ) = body.deserialize().unwrap();
                            let word = |value: &OwnedValue| {
                                value.downcast_ref::<&str>().unwrap().to_owned()
                            };
                            let keys = asked.iter().map(|(id, about)| {
                                assert!(!word(&about["description"]).is_empty());
                                (id.clone(), word(&about["preferred_trigger"]))
                            });
                            let _ = say.send(Call::Bind(session.to_string(), keys.collect()));
                            let given: Vec<_> = (asked.iter().enumerate())
                                .map(|(i, (id, _))| {
                                    let key = Value::from(if i == 0 { "Press F9" } else { "" });
                                    let about = HashMap::from([("trigger_description", key)]);
                                    (id.as_str(), about)
                                })
                                .collect();
                            let results = HashMap::from([("shortcuts", Value::from(given))]);
                            let (path, no) = (made("request", "bind"), u32::from(sessions == 2));
                            answer(&bus, &header, path, no, results).await;
                        }
                        _ => {}
                    }
                }
            })
        });
        (bus, heard)
    }

    #[test]
    #[ignore = "needs a session bus of its own, see above"]
    fn a_portal_gives_keys_and_says_when_they_are_down() {
        let wait = Duration::from_secs(5);
        assert_eq!(way(), Way::None);
        let (bus, calls) = portal();
        assert_eq!(way(), Way::Desktop(vec![]));
        let (say, said) = mpsc::channel();
        let mut desk = Desk::start(Box::new(move |told| drop(say.send(told))));
        let mute = (0, chord("KeyM", [true, false, true, false]));
        let keys = vec![(TALK, chord("F8", [false; 4])), mute];
        desk.listen(keys.clone());
        let app = Call::App(crate::instance::NAME.into());
        assert_eq!(calls.recv_timeout(wait).unwrap(), app);
        let Call::Bind(session, asked) = calls.recv_timeout(wait).unwrap() else {
            panic!("no shortcuts asked for");
        };
        let named = |id: &str, key: &str| (id.to_owned(), key.to_owned());
        let wanted = [
            named("push-to-talk", "F8"),
            named("toggle-mute", "CTRL+SHIFT+m"),
        ];
        assert_eq!(asked, wanted);
        let told = || said.recv_timeout(wait).unwrap();
        let labels = vec![(TALK, "Press F9".into()), (0, String::new())];
        assert_eq!(told(), Told::Way(Way::Desktop(labels)));

        let session = ObjectPath::try_from(session).unwrap();
        let signal = |of: &ObjectPath, name: &str, id: &str| {
            let body = (of, id, 0u64, HashMap::<&str, Value>::new());
            let sent = bus.emit_signal(None::<&str>, PATH, SHORTCUTS, name, &body);
            pollster::block_on(sent).unwrap()
        };
        let key = |action, down| Told::Key(action, down, By::Desktop);
        // Another program's session, a shortcut nobody knows, then ours.
        let other = ObjectPath::try_from(format!("{PATH}/session/1_1/x")).unwrap();
        signal(&other, "Activated", "push-to-talk");
        signal(&session, "Activated", "toggle-camera");
        signal(&session, "Activated", "push-to-talk");
        assert_eq!(told(), key(TALK, true));
        // Said again as the key repeats.
        signal(&session, "Activated", "push-to-talk");
        signal(&session, "Activated", "toggle-mute");
        assert_eq!(told(), key(0, true));
        signal(&session, "Deactivated", "push-to-talk");
        assert_eq!(told(), key(TALK, false));
        // The desktop ends the session with the key down.
        signal(&session, "Activated", "push-to-talk");
        assert_eq!(told(), key(TALK, true));
        let why = (HashMap::<&str, Value>::new(),);
        let sent = bus.emit_signal(None::<&str>, &session, SESSION, "Closed", &why);
        pollster::block_on(sent).unwrap();
        assert_eq!([told(), told()], [key(0, false), key(TALK, false)]);

        // The next session is refused.
        desk.ask(keys[..1].to_vec(), false);
        assert_eq!(told(), Told::Refused);
        // One that listens lets its key go as it is told to stop, and as
        // the portal leaves the bus.
        for leaves in [false, true] {
            desk.listen(keys[..1].to_vec());
            assert!(matches!(told(), Told::Way(Way::Desktop(_))));
            signal(&session_of(&calls), "Activated", "push-to-talk");
            assert_eq!(told(), key(TALK, true));
            if leaves {
                pollster::block_on(bus.release_name(NAME)).unwrap();
            } else {
                desk.listen(vec![]);
            }
            assert_eq!(told(), key(TALK, false));
        }
        assert!(said.try_recv().is_err());
    }
    /// The session of the last shortcuts asked for.
    fn session_of(calls: &mpsc::Receiver<Call>) -> ObjectPath<'static> {
        let last = calls.try_iter().filter_map(|call| match call {
            Call::Bind(session, _) => Some(session),
            Call::App(_) => None,
        });
        ObjectPath::try_from(last.last().unwrap()).unwrap()
    }
}
