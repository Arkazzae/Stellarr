//! The helper's own script inside the page's frames (`inject.js`): pointer
//! lock, which a windowless view does not have, and what a frame copies,
//! since the engine's clipboard is its own.
//!
//! It goes in through the engine's DevTools protocol, from the browser
//! process only: a binding that is the script's one way out, the script to
//! run before every new document, and auto-attach, so that a frame the
//! engine puts in a process of its own (the activity's sandboxed frame is
//! one) gets both too. The Page and Runtime domains have to be on for the
//! script and the binding. Frames are not held back until they have them
//! (with the protocol's wait a frame in another process never started), so
//! should a frame's first document start first, the script also runs as
//! each frame's context is made; it does nothing where it ran already. Every message is answered on the UI
//! thread; no lock is held while the engine is called, since it may answer
//! at once.
//!
//! The same sessions tell the app's log what the videos of every frame do and
//! which frame lost its process ([`media`]). A provider's player gets that
//! alone: it runs as its provider wrote it, with no script of the helper's
//! among its own. On Linux, where the engine's clipboard is not the
//! system's, a script in a world of its own beside the player's
//! (`copied.js`) hands on what the player copies.
//!
//! What the person pastes goes the other way: the engine pastes, so that the
//! page hears of it as in a browser, from the system's clipboard or, on
//! Linux, from its own, which the helper's host page fills first.

use super::{browser_host, shows_player};
use crate::cef::{self, Object, Ref, Text, call, zeroed};
use crate::{note, state, tell};
use serde_json::{Value, json};
use std::ffi::{c_int, c_void};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use stellarr_engine::wire::{FromHelper, Media};

mod media;

// SAFETY: both are CEF structs whose first field is the reference count base.
unsafe impl cef::Counted for cef::cef_dev_tools_message_observer_t {}
unsafe impl cef::Counted for cef::cef_registration_t {}

/// The binding the script takes and removes before the page's scripts run.
const BINDING: &str = "__stellarrHelper";
static SCRIPT: LazyLock<String> = LazyLock::new(|| with_selected(include_str!("inject.js")));
/// The world beside a player's own, and the script there.
const WORLD: &str = "stellarr";
static COPIED: LazyLock<String> = LazyLock::new(|| with_selected(include_str!("copied.js")));
/// Whether the engine's clipboard is its own and not the system's.
const OWN_CLIPBOARD: bool = cfg!(target_os = "linux");
/// The longest copied text passed on, as the script also keeps it.
const MOST_COPIED: usize = 1 << 20;
/// How often what frames logged is let go.
const RELEASE_EVERY: Duration = Duration::from_secs(2);

/// One frame's script: its DevTools session (none for the browser's own
/// target) and its context there.
#[derive(Clone, Debug, PartialEq)]
struct Frame {
    session: Option<String>,
    context: i64,
}

/// A frame in another process: its session, the engine's name for it and its
/// address, less the query.
#[derive(Clone)]
struct Child {
    session: String,
    target: String,
    url: String,
}

/// What the engine says of a frame: its name and its address.
fn target(info: &Value) -> (String, String) {
    let text = |key: &str| info[key].as_str().unwrap_or_default();
    (text("targetId").into(), crate::bare(text("url")).into())
}

#[derive(Default)]
struct Inject {
    registration: Option<Ref<cef::cef_registration_t>>,
    /// The frame that holds the pointer or asked for it.
    lock: Option<Frame>,
    /// Motion the frame has not been handed yet, and the call handing over
    /// the last, while it runs.
    motion: (f32, f32),
    moving: Option<i64>,
    /// The text the page copied last, which the engine's clipboard still has.
    copied: Option<String>,
    /// The call that fills the engine's clipboard, while it runs, and with
    /// what.
    filling: Option<(i64, String)>,
    /// When what frames logged was last let go.
    released: Option<Instant>,
    /// The sessions of the frames in other processes.
    sessions: Vec<Child>,
    /// The videos and sounds the page plays.
    players: media::Players,
}

static INJECT: LazyLock<Mutex<Inject>> = LazyLock::new(Default::default);
static NEXT: AtomicI64 = AtomicI64::new(1);

fn inject() -> MutexGuard<'static, Inject> {
    INJECT.lock().unwrap_or_else(|e| e.into_inner())
}

/// Sends one DevTools command as `id`.
fn send_as(id: i64, session: Option<&str>, method: &str, params: Value) {
    let mut message = json!({ "id": id, "method": method, "params": params });
    if let Some(session) = session {
        message["sessionId"] = session.into();
    }
    let bytes = message.to_string();
    let Some(host) = browser_host() else {
        return;
    };
    let host = host.ptr();
    // SAFETY: a live host on the UI thread; the bytes are copied.
    unsafe { call!(host.send_dev_tools_message(bytes.as_ptr().cast(), bytes.len())) };
}

pub(super) fn send(session: Option<&str>, method: &str, params: Value) -> i64 {
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    send_as(id, session, method, params);
    id
}

/// Calls the script's receiver in a frame: `lock(true)`, `move(2,-1)`.
fn call_in(frame: &Frame, id: i64, what: &str) {
    let params = json!({
        "expression": format!("window.__stellarrInput?.{what}"),
        "contextId": frame.context,
        "silent": true,
    });
    send_as(id, frame.session.as_deref(), "Runtime.evaluate", params);
}

/// A script that takes `selected`, together with it.
fn with_selected(script: &str) -> String {
    let selected = include_str!("selected.js");
    format!("(selected => {{\n{script}\n}})(\n{selected}\n);")
}

/// The binding for the worlds beside a player's that are there. The protocol
/// gives it to later ones only with the Runtime domain on, which a page can
/// tell, so it is asked for again with each document.
fn bind_beside(session: Option<&str>) {
    let params = json!({ "name": BINDING, "executionContextName": WORLD });
    send(session, "Runtime.addBinding", params);
}

/// The binding and the script for one target, but in a player, what its
/// videos and its process do, and the same for the frames below it in other
/// processes.
fn prepare(session: Option<&str>) {
    if !shows_player() {
        send(session, "Page.enable", json!({}));
        send(session, "Runtime.enable", json!({}));
        send(session, "Runtime.addBinding", json!({ "name": BINDING }));
        send(
            session,
            "Page.addScriptToEvaluateOnNewDocument",
            json!({ "source": *SCRIPT }),
        );
    } else if OWN_CLIPBOARD {
        send(session, "Page.enable", json!({}));
        send(
            session,
            "Page.addScriptToEvaluateOnNewDocument",
            json!({ "source": *COPIED, "worldName": WORLD, "runImmediately": true }),
        );
        bind_beside(session);
    }
    send(session, "Media.enable", json!({}));
    send(session, "Inspector.enable", json!({}));
    send(
        session,
        "Target.setAutoAttach",
        json!({ "autoAttach": true, "waitForDebuggerOnStart": false, "flatten": true }),
    );
}

unsafe extern "C" fn message(
    _this: *mut cef::cef_dev_tools_message_observer_t,
    browser: *mut cef::cef_browser_t,
    message: *const c_void,
    size: usize,
) -> c_int {
    // SAFETY: the browser's reference is ours; CEF lends `size` bytes of
    // JSON for the duration of the call.
    unsafe {
        let _browser = Ref::adopt(browser);
        if message.is_null() {
            return 1;
        }
        let bytes = std::slice::from_raw_parts(message.cast::<u8>(), size);
        if let Ok(value) = serde_json::from_slice::<Value>(bytes) {
            hear(&value)
        }
    }
    1
}

/// Lets go of what every frame logged, which the protocol keeps.
fn release() {
    let sessions = inject().sessions.clone();
    for session in std::iter::once(None).chain(sessions.iter().map(|s| Some(s.session.as_str()))) {
        send(
            session,
            "Runtime.releaseObjectGroup",
            json!({ "objectGroup": "console" }),
        );
        send(session, "Runtime.discardConsoleEntries", json!({}));
    }
}

/// The address of the frame a session is for, less its query.
fn frame_of(session: Option<&str>) -> String {
    let inject = inject();
    let mut sessions = inject.sessions.iter();
    let child = session.and_then(|session| sessions.find(|child| child.session == session));
    child.map(|child| child.url.clone()).unwrap_or_default()
}

/// Starts it for the browser that was just made.
pub(super) fn attach() {
    let Some(host) = browser_host() else {
        return;
    };
    let mut cef: cef::cef_dev_tools_message_observer_t = zeroed();
    cef.on_dev_tools_message = Some(message);
    let observer = Object::create(cef, ());
    let host = host.ptr();
    // SAFETY: a live host on the UI thread; the observer's reference goes
    // to CEF and the registration's is ours.
    let registration = unsafe {
        Ref::adopt(call!(
            host.add_dev_tools_message_observer(observer.into_raw())
        ))
    };
    if registration.is_none() {
        note(3, "no DevTools observer: no pointer lock or copying".into());
        return;
    }
    inject().registration = registration;
    prepare(None);
}

/// The browser is closing.
pub(super) fn detach() {
    *inject() = Inject::default();
}

fn hear(message: &Value) {
    let session = message["sessionId"].as_str();
    if let Some(id) = message["id"].as_i64() {
        if let Some(error) = message.get("error") {
            note(1, format!("DevTools command {id}: {error}"));
        }
        let (handed, filled) = {
            let mut inject = inject();
            let handed = inject.moving == Some(id);
            if handed {
                inject.moving = None;
            }
            (handed, inject.filling.take_if(|(call, _)| *call == id))
        };
        if handed {
            flush();
        }
        if let Some((_, text)) = filled {
            if message["result"]["result"]["value"] == true {
                paste_now()
            } else {
                commit(&text)
            }
        }
        return;
    }
    let params = &message["params"];
    match message["method"].as_str() {
        Some("Target.attachedToTarget") => {
            let Some(child) = params["sessionId"].as_str() else {
                return;
            };
            if matches!(
                params["targetInfo"]["type"].as_str(),
                Some("iframe" | "page")
            ) {
                let (target, url) = target(&params["targetInfo"]);
                inject().sessions.push(Child {
                    session: child.into(),
                    target,
                    url,
                });
                prepare(Some(child));
            }
            send(Some(child), "Runtime.runIfWaitingForDebugger", json!({}));
        }
        // A frame is attached before its page is there, and has its address
        // from here.
        Some("Target.targetInfoChanged") => {
            let (target, url) = target(&params["targetInfo"]);
            let mut inject = inject();
            for child in inject.sessions.iter_mut().filter(|c| c.target == target) {
                child.url.clone_from(&url);
            }
        }
        Some("Runtime.executionContextCreated")
            if params["context"]["auxData"]["isDefault"] == true =>
        {
            let Some(context) = params["context"]["id"].as_i64() else {
                return;
            };
            let params = json!({ "expression": *SCRIPT, "contextId": context, "silent": true });
            send(session, "Runtime.evaluate", params);
        }
        Some("Page.frameNavigated" | "Page.loadEventFired") if shows_player() => {
            bind_beside(session)
        }
        // The Runtime domain keeps what a frame logs for the protocol; it
        // is let go now and then so that a chatty page does not grow.
        Some("Runtime.consoleAPICalled" | "Runtime.exceptionThrown") => {
            let due = {
                let mut inject = inject();
                let due = inject.released.is_none_or(|t| t.elapsed() >= RELEASE_EVERY);
                if due {
                    inject.released = Some(Instant::now());
                }
                due
            };
            if due {
                release();
            }
        }
        Some("Inspector.targetCrashed") => {
            // The page's own process is told by CEF (`Crashed`).
            if session.is_some() {
                let url = frame_of(session);
                tell(FromHelper::Lost { url });
            }
        }
        Some("Media.playerEventsAdded") => {
            let events = params["events"].as_array().into_iter().flatten();
            play(session, params, events.filter_map(media::event).collect())
        }
        Some("Media.playerErrorsRaised") => {
            let errors = params["errors"].as_array().into_iter().flatten();
            play(session, params, errors.map(media::error).collect())
        }
        Some("Target.detachedFromTarget") => {
            let gone = params["sessionId"].as_str();
            inject()
                .sessions
                .retain(|child| Some(child.session.as_str()) != gone);
            inject().players.leave(gone);
            let held = inject()
                .lock
                .as_ref()
                .is_some_and(|f| f.session.as_deref() == gone);
            if held {
                let mut inject = inject();
                inject.lock = None;
                inject.motion = (0.0, 0.0);
                drop(inject);
                tell(FromHelper::PointerLock(false));
            }
        }
        Some("Runtime.bindingCalled") if params["name"] == BINDING => {
            let (Some(context), Some(payload)) = (
                params["executionContextId"].as_i64(),
                params["payload"].as_str(),
            ) else {
                return;
            };
            let frame = Frame {
                session: session.map(String::from),
                context,
            };
            if let Ok(ask) = serde_json::from_str::<Value>(payload) {
                called(frame, &ask)
            }
        }
        _ => {}
    }
}

/// Tells the app what one video or sound did.
fn play(session: Option<&str>, params: &Value, events: Vec<Media>) {
    let Some(id) = params["playerId"].as_str() else {
        return;
    };
    if events.is_empty() {
        return;
    }
    let url = frame_of(session);
    let player = inject().players.number(session, id);
    if events.contains(&Media::Gone) {
        inject().players.forget(id);
    }
    for event in events {
        let url = url.clone();
        tell(FromHelper::Media { url, player, event });
    }
}

/// Whether the release declared pointer lock.
fn may_lock() -> bool {
    state()
        .open
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|o| o.permissions.iter().any(|p| p == "input.pointerLock"))
}

/// What the script asked.
fn called(frame: Frame, ask: &Value) {
    match ask["kind"].as_str() {
        Some("lock") => {
            if !may_lock() {
                call_in(&frame, NEXT.fetch_add(1, Ordering::Relaxed), "lock(false)");
                tell(FromHelper::Denied {
                    what: "pointer lock".into(),
                    origin: String::new(),
                });
                return;
            }
            let before = inject().lock.replace(frame.clone());
            // Another frame that held it or asked loses it.
            if let Some(before) = before.filter(|b| *b != frame) {
                call_in(&before, NEXT.fetch_add(1, Ordering::Relaxed), "lock(false)");
            }
            tell(FromHelper::PointerLock(true));
        }
        Some("unlock") => {
            let held = {
                let mut inject = inject();
                let held = inject.lock.as_ref() == Some(&frame);
                if held {
                    inject.lock = None;
                    inject.motion = (0.0, 0.0);
                }
                held
            };
            if held {
                tell(FromHelper::PointerLock(false));
            }
        }
        Some("video") => {
            if let Some(code) = ask["code"].as_i64().and_then(|code| code.try_into().ok()) {
                tell(FromHelper::Unplayable { code });
            }
        }
        Some("copy") => {
            if let Some(text) = ask["text"].as_str().filter(|t| t.len() <= MOST_COPIED) {
                inject().copied = Some(text.into());
                tell(FromHelper::Clipboard { text: text.into() });
            }
        }
        _ => {}
    }
}

/// The person pastes in the page; `text` is what the system's clipboard holds
/// in words.
pub(super) fn paste(text: &str) {
    // What the page copied itself is there whole, with its formatting.
    if !OWN_CLIPBOARD || inject().copied.as_deref() == Some(text) {
        return paste_now();
    }
    if text.is_empty() {
        return;
    }
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    {
        let mut inject = inject();
        inject.copied = None;
        inject.filling = Some((id, text.into()));
    }
    // The top frame is the helper's own page, with none of the activity's
    // scripts.
    let give = "text => {
        addEventListener('copy', event => {
            event.clipboardData.setData('text/plain', text);
            event.preventDefault();
        }, { once: true });
        return document.execCommand('copy');
    }";
    let params = json!({
        "expression": format!("({give})({})", Value::from(text)),
        "userGesture": true,
        "returnByValue": true,
        "silent": true,
    });
    send_as(id, None, "Runtime.evaluate", params);
}

/// Pastes what the engine's clipboard holds where the page has its focus.
fn paste_now() {
    let Some(browser) = state().browser.lock().unwrap().clone() else {
        return;
    };
    let browser = browser.ptr();
    // SAFETY: a live browser on the UI thread; the frame's reference is ours.
    unsafe {
        if let Some(frame) = Ref::adopt(call!(browser.get_focused_frame())) {
            let frame = frame.ptr();
            call!(frame.paste());
        }
    }
}

/// Types the text, for a clipboard that did not take it.
fn commit(text: &str) {
    let Some(host) = browser_host() else {
        return;
    };
    let (host, text) = (host.ptr(), Text::new(text));
    // SAFETY: a live host on the UI thread; the text is lent.
    unsafe { call!(host.ime_commit_text(&text.cef(), &super::NO_RANGE, 0)) };
}

/// The app's answer: it holds the pointer for the frame that asked, or it
/// refused or let go.
pub(super) fn grant(granted: bool) {
    let frame = {
        let mut inject = inject();
        let frame = inject.lock.clone();
        if !granted {
            inject.lock = None;
            inject.motion = (0.0, 0.0);
        }
        frame
    };
    match frame {
        Some(frame) => {
            let what = if granted { "lock(true)" } else { "lock(false)" };
            call_in(&frame, NEXT.fetch_add(1, Ordering::Relaxed), what);
        }
        // Nobody asks any more: the app gets it back.
        None if granted => tell(FromHelper::PointerLock(false)),
        None => {}
    }
}

/// The held pointer moved. One call to the frame at a time; what arrives
/// meanwhile goes with the next.
pub(super) fn motion(dx: f32, dy: f32) {
    if !(dx.is_finite() && dy.is_finite()) {
        return;
    }
    let idle = {
        let mut inject = inject();
        inject.motion.0 += dx;
        inject.motion.1 += dy;
        inject.moving.is_none()
    };
    if idle {
        flush();
    }
}

fn flush() {
    let (frame, (dx, dy), id) = {
        let mut inject = inject();
        let Some(frame) = inject.lock.clone() else {
            inject.motion = (0.0, 0.0);
            return;
        };
        let motion = std::mem::take(&mut inject.motion);
        if motion == (0.0, 0.0) {
            return;
        }
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        inject.moving = Some(id);
        (frame, motion, id)
    };
    call_in(&frame, id, &format!("move({dx},{dy})"));
}
