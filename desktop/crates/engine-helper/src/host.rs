//! The host page: served by the helper itself at the instance's own address
//! under `/_stellarr/host/`, so that it may frame the activity under the
//! instance's unchanged headers, and its one way out, the bridge.
//!
//! The page posts each of the frame's calls to `/_stellarr/host/bridge`. The
//! helper answers `hello` itself and hands everything else to the app, which
//! performs the call with its own signed-in client and replies; the account
//! session never enters the engine. Only the main frame's requests are
//! answered here, and only while the main frame shows the host page.
//!
//! An activity with an origin of its own (`apart`) is framed there.
//!
//! A video provider's player gets a page of its own there (`player`): no
//! scripts, no bridge, and limits on what the player fetches.

use crate::cef::{self, Object, Ref, Text, call, zeroed};
use crate::{apart, player, state, tell};
use std::collections::HashMap;
use std::ffi::{c_int, c_void};
use std::sync::{LazyLock, Mutex};
use stellarr_engine::wire::{self, FromHelper, Open};

const PREFIX: &str = "/_stellarr/host/";
/// The page the app frames in place of an activity to test the engine, with
/// no instance to serve one (`--engine-test`).
const TEST: &str = "test.html";

/// The largest bridge request the page may send: a 16 MiB shared file in
/// base64 (about 21.4 MiB) with room for the rest of its JSON. Larger ones
/// are refused here, since the stream to the app would not take them.
const MAX_BRIDGE: usize = 24 << 20;
const _: () = assert!(MAX_BRIDGE + 64 <= wire::MAX_MESSAGE);

/// The host page's address on the instance.
pub(crate) fn page(origin: &str) -> String {
    format!("{origin}{PREFIX}index.html")
}

fn prefix(origin: &str) -> String {
    format!("{origin}{PREFIX}")
}

/// The page and the SDK's host modules, laid out as the page imports them.
/// The devices alone are the page's own: the app opens them, not the engine.
fn file(path: &str) -> Option<(&'static str, &'static str)> {
    const JS: &str = "text/javascript";
    Some(match path {
        "index.html" => ("text/html", include_str!("host/index.html")),
        "host.js" => (JS, include_str!("host/host.js")),
        "bridge.js" => (JS, include_str!("host/bridge.js")),
        "tiles.js" => (JS, include_str!("host/tiles.js")),
        TEST => ("text/html", include_str!("host/test.html")),
        "sdk/host/frame.js" => (JS, include_str!("../../../../sdk/host/frame.js")),
        "sdk/host/media-host.js" => (JS, include_str!("../../../../sdk/host/media-host.js")),
        "sdk/host/devices.js" => (JS, include_str!("host/devices.js")),
        "sdk/host/assets.js" => (JS, include_str!("../../../../sdk/host/assets.js")),
        "sdk/host/asset-store.js" => (JS, include_str!("../../../../sdk/host/asset-store.js")),
        "sdk/host/shared-files.js" => (JS, include_str!("../../../../sdk/host/shared-files.js")),
        "sdk/media.js" => (JS, include_str!("../../../../sdk/media.js")),
        _ => return None,
    })
}

/// A response the helper writes itself.
#[derive(Default)]
struct Served {
    status: i32,
    mime: &'static str,
    headers: Vec<(&'static str, String)>,
    body: Vec<u8>,
    offset: usize,
    /// The bridge call this response waits for.
    waiting: Option<u64>,
}

type Handler = Object<cef::cef_resource_handler_t, Mutex<Served>>;

struct Waiter {
    handler: Ref<cef::cef_resource_handler_t>,
    callback: Ref<cef::cef_callback_t>,
}

static WAITING: LazyLock<Mutex<HashMap<u64, Waiter>>> = LazyLock::new(Default::default);

fn headers(open: &Open) -> Vec<(&'static str, String)> {
    let (origin, src) = (&open.origin, &open.src);
    let policy = if open.player {
        player::policy(src)
    } else {
        let files = src.rfind('/').map_or(src.as_str(), |end| &src[..=end]);
        format!(
            "default-src 'none'; script-src {origin}{PREFIX}; connect-src {origin}{PREFIX}bridge; frame-src {files}; style-src 'unsafe-inline'; img-src data: blob:; base-uri 'none'; form-action 'none'; object-src 'none'; frame-ancestors 'none'"
        )
    };
    let mut headers = vec![
        ("Content-Security-Policy", policy),
        ("Cache-Control", "no-store".into()),
        ("X-Content-Type-Options", "nosniff".into()),
        ("Referrer-Policy", "strict-origin-when-cross-origin".into()),
    ];
    if open.pass.is_some() {
        // With `isolate-origins`, no process for the page that the activity
        // is in, though the two may share a registrable domain.
        headers.push(("Origin-Agent-Cluster", "?1".into()));
    }
    headers
}

/// The test page's own limits, which are no wider than an activity's.
fn test_headers() -> Vec<(&'static str, String)> {
    let policy = "sandbox allow-scripts; default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'";
    vec![
        ("Content-Security-Policy", policy.into()),
        ("Cache-Control", "no-store".into()),
    ]
}

fn json(value: &serde_json::Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap_or_default()
}

/// What the page learns about its activity without asking the app.
fn hello() -> serde_json::Value {
    let open = state().open.lock().unwrap();
    let Some(open) = open.as_ref() else {
        return serde_json::json!({});
    };
    serde_json::json!({
        "origin": open.origin,
        "src": open.src,
        "own": open.pass.is_some(),
        "title": open.title,
        "permissions": open.permissions,
        "embedHosts": open.embed_hosts,
        "locale": open.locale,
        "volume": open.volume,
        "dock": open.dock,
        "files": open.files,
        "gifs": open.gifs,
    })
}

/// The bytes of a request's body, or `None` past `MAX_BRIDGE`.
unsafe fn body(request: *mut cef::cef_request_t) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    // SAFETY: a live request; the post data and each element come with a
    // reference that is ours.
    unsafe {
        let Some(post) = Ref::adopt(call!(request.get_post_data())) else {
            return Some(bytes);
        };
        let post = post.ptr();
        let mut count = call!(post.get_element_count());
        let mut elements = vec![std::ptr::null_mut(); count];
        call!(post.get_elements(&mut count, elements.as_mut_ptr()));
        let elements: Vec<_> = elements
            .into_iter()
            .take(count)
            .filter_map(|e| Ref::adopt(e))
            .collect();
        let total: usize = elements
            .iter()
            .map(|e| {
                let e = e.ptr();
                call!(e.get_bytes_count())
            })
            .sum();
        if total > MAX_BRIDGE {
            return None;
        }
        for element in &elements {
            let element = element.ptr();
            let size = call!(element.get_bytes_count());
            let start = bytes.len();
            bytes.resize(start + size, 0);
            let read = call!(element.get_bytes(size, bytes[start..].as_mut_ptr().cast()));
            bytes.truncate(start + read);
        }
    }
    Some(bytes)
}

/// Whether a bridge request is the page's `hello`, which is small: larger
/// bodies are not parsed here at all.
fn is_hello(body: &[u8]) -> bool {
    body.len() <= 4096
        && serde_json::from_slice::<serde_json::Value>(body)
            .is_ok_and(|message| message["kind"] == "hello")
}

unsafe extern "C" fn open(
    this: *mut cef::cef_resource_handler_t,
    request: *mut cef::cef_request_t,
    handle_request: *mut c_int,
    callback: *mut cef::cef_callback_t,
) -> c_int {
    // SAFETY: `this` is a handler made in `resource_handler`; the request
    // and callback references are ours.
    unsafe {
        let Some(request) = Ref::adopt(request) else {
            return 0;
        };
        let callback = Ref::adopt(callback);
        let request = request.ptr();
        let url = cef::take(call!(request.get_url()));
        let method = cef::take(call!(request.get_method()));
        let Some(shown) = state().open.lock().unwrap().clone() else {
            return 0;
        };
        let path = url
            .strip_prefix(&prefix(&shown.origin))
            .unwrap_or_default()
            .split(['?', '#'])
            .next()
            .unwrap_or_default()
            .to_owned();
        let mut served = Handler::data(this).lock().unwrap();
        served.headers = if path == TEST {
            test_headers()
        } else {
            headers(&shown)
        };
        *handle_request = 1;
        if shown.player && path == "index.html" && method == "GET" {
            served.status = 200;
            served.mime = "text/html";
            served.body = player::page(&shown.title, &shown.src).into_bytes();
            return 1;
        }
        if path == "bridge" && method == "POST" && !shown.player {
            served.mime = "application/json";
            let Some(body) = body(request) else {
                served.status = 413;
                served.body = json(&serde_json::json!({
                    "error": "The request is too large.",
                    "status": 413,
                    "code": "tooLarge",
                }));
                return 1;
            };
            if is_hello(&body) {
                served.status = 200;
                served.body = json(&hello());
                return 1;
            }
            let (Some(callback), Some(handler)) = (callback, Ref::share(this)) else {
                return 0;
            };
            let id = crate::next_request();
            served.waiting = Some(id);
            WAITING
                .lock()
                .unwrap()
                .insert(id, Waiter { handler, callback });
            drop(served);
            *handle_request = 0;
            tell(FromHelper::Bridge {
                id,
                body: String::from_utf8_lossy(&body).into_owned(),
            });
            return 1;
        }
        match file(&path).filter(|_| method == "GET" && !shown.player) {
            Some((mime, text)) => {
                served.status = 200;
                served.mime = mime;
                served.body = text.as_bytes().to_vec();
            }
            None => {
                served.status = 404;
                served.mime = "text/plain";
                served.body = b"Not found".to_vec();
            }
        }
        1
    }
}

/// The app's answer to bridge call `id`.
pub(crate) fn reply(id: u64, ok: bool, body: String) {
    let Some(waiter) = WAITING.lock().unwrap().remove(&id) else {
        return;
    };
    // SAFETY: the handler is ours (made in `resource_handler`) and alive
    // while we hold its reference; the callback may run on any thread.
    unsafe {
        {
            let mut served = Handler::data(waiter.handler.ptr()).lock().unwrap();
            served.waiting = None;
            served.status = if ok { 200 } else { 502 };
            served.body = body.into_bytes();
        }
        let callback = waiter.callback.ptr();
        call!(callback.cont());
    }
}

unsafe extern "C" fn response_headers(
    this: *mut cef::cef_resource_handler_t,
    response: *mut cef::cef_response_t,
    length: *mut i64,
    _redirect: *mut cef::cef_string_t,
) {
    // SAFETY: as in `open`; the response reference is ours.
    unsafe {
        let Some(response) = Ref::adopt(response) else {
            return;
        };
        let response = response.ptr();
        let served = Handler::data(this).lock().unwrap();
        call!(response.set_status(served.status));
        let mime = Text::new(served.mime);
        call!(response.set_mime_type(&mime.cef()));
        if served.mime.starts_with("text/") || served.mime.ends_with("json") {
            let charset = Text::new("utf-8");
            call!(response.set_charset(&charset.cef()));
        }
        for (name, value) in &served.headers {
            let (name, value) = (Text::new(name), Text::new(value));
            call!(response.set_header_by_name(&name.cef(), &value.cef(), 1));
        }
        *length = served.body.len() as i64;
    }
}

unsafe extern "C" fn read(
    this: *mut cef::cef_resource_handler_t,
    out: *mut c_void,
    wanted: c_int,
    done: *mut c_int,
    callback: *mut cef::cef_resource_read_callback_t,
) -> c_int {
    // SAFETY: as in `open`; `out` holds `wanted` bytes.
    unsafe {
        let _callback = Ref::adopt(callback);
        let mut served = Handler::data(this).lock().unwrap();
        let left = served.body.len() - served.offset;
        let count = left.min(wanted.max(0) as usize);
        std::ptr::copy_nonoverlapping(
            served.body[served.offset..].as_ptr(),
            out.cast::<u8>(),
            count,
        );
        served.offset += count;
        *done = count as c_int;
        (count > 0) as c_int
    }
}

unsafe extern "C" fn skip(
    this: *mut cef::cef_resource_handler_t,
    wanted: i64,
    skipped: *mut i64,
    callback: *mut cef::cef_resource_skip_callback_t,
) -> c_int {
    // SAFETY: as in `read`.
    unsafe {
        let _callback = Ref::adopt(callback);
        let mut served = Handler::data(this).lock().unwrap();
        let left = served.body.len() - served.offset;
        let count = left.min(wanted.max(0) as usize);
        served.offset += count;
        *skipped = count as i64;
        (count > 0) as c_int
    }
}

unsafe extern "C" fn cancel(this: *mut cef::cef_resource_handler_t) {
    // SAFETY: as in `open`.
    let waiting = unsafe { Handler::data(this) }
        .lock()
        .unwrap()
        .waiting
        .take();
    if let Some(id) = waiting {
        WAITING.lock().unwrap().remove(&id);
    }
}

pub(crate) fn resource_handler() -> Ref<cef::cef_resource_handler_t> {
    let mut cef: cef::cef_resource_handler_t = zeroed();
    cef.open = Some(open);
    cef.get_response_headers = Some(response_headers);
    cef.read = Some(read);
    cef.skip = Some(skip);
    cef.cancel = Some(cancel);
    Object::create(cef, Mutex::new(Served::default()))
}

// --- Which requests the helper answers, and what the app hears of the rest. ---

/// Whether the helper answers this request itself.
unsafe fn ours(frame: *mut cef::cef_frame_t, request: *mut cef::cef_request_t) -> bool {
    if frame.is_null() || request.is_null() {
        return false;
    }
    // SAFETY: live objects lent by the caller.
    let (main, url) = unsafe {
        let main = call!(frame.is_main()) != 0;
        (main, cef::take(call!(request.get_url())))
    };
    let shown = state().open.lock().unwrap();
    shown.as_ref().is_some_and(|open| answers(open, main, &url))
}

/// The host page's own request: from the main frame, below the prefix. The
/// main frame shows nothing but the host page (`before_browse`), so its
/// address is not read: the page's request for its script can arrive before
/// the browser has noted that the page committed, and then went to the
/// instance instead, so the page never got its script. A frame gets the test
/// page alone, and only when the app shows that in an activity's place.
fn answers(open: &Open, main: bool, url: &str) -> bool {
    let prefix = prefix(&open.origin);
    if main {
        return url.starts_with(&prefix);
    }
    shows_test(open) && url.split('#').next() == Some(open.src.as_str())
}

fn shows_test(open: &Open) -> bool {
    open.src.strip_prefix(&prefix(&open.origin)) == Some(TEST)
}

/// Whether the app tests the engine, and wants to hear why a picture is late.
pub(crate) fn tested() -> bool {
    state()
        .open
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(shows_test)
}

unsafe extern "C" fn resource_handler_for(
    _this: *mut cef::cef_resource_request_handler_t,
    browser: *mut cef::cef_browser_t,
    frame: *mut cef::cef_frame_t,
    request: *mut cef::cef_request_t,
) -> *mut cef::cef_resource_handler_t {
    // SAFETY: references ours.
    unsafe {
        let _browser = Ref::adopt(browser);
        let frame = Ref::adopt(frame);
        let request = Ref::adopt(request);
        let (Some(frame), Some(request)) = (frame, request) else {
            return std::ptr::null_mut();
        };
        if ours(frame.ptr(), request.ptr()) {
            resource_handler().into_raw()
        } else {
            std::ptr::null_mut()
        }
    }
}

/// The address of the player shown, None for an activity.
pub(crate) fn player_shown() -> Option<String> {
    let open = state().open.lock().unwrap();
    open.as_ref().filter(|o| o.player).map(|o| o.src.clone())
}

/// Whether a player's request goes out; an activity's always does, under the
/// instance's own headers. Asked again for each address a redirect leads to.
unsafe extern "C" fn before_resource_load(
    _this: *mut cef::cef_resource_request_handler_t,
    browser: *mut cef::cef_browser_t,
    frame: *mut cef::cef_frame_t,
    request: *mut cef::cef_request_t,
    callback: *mut cef::cef_callback_t,
) -> cef::cef_return_value_t {
    // SAFETY: references ours; a request of a worker has no frame.
    unsafe {
        let _browser = Ref::adopt(browser);
        let _callback = Ref::adopt(callback);
        let frame = Ref::adopt(frame);
        let Some(request) = Ref::adopt(request) else {
            return cef::RV_CANCEL;
        };
        if player_shown().is_none() {
            return cef::RV_CONTINUE;
        }
        let main = frame.as_ref().is_some_and(|f| {
            let f = f.ptr();
            call!(f.is_main()) != 0
        });
        if main {
            // The page itself asks for nothing but itself.
            let frame = frame.as_ref().map_or(std::ptr::null_mut(), |f| f.ptr());
            return if ours(frame, request.ptr()) {
                cef::RV_CONTINUE
            } else {
                cef::RV_CANCEL
            };
        }
        let request = request.ptr();
        let url = cef::take(call!(request.get_url()));
        if player::fetches(&url) {
            return cef::RV_CONTINUE;
        }
        tell(FromHelper::Refused {
            what: "address".into(),
            url,
        });
    }
    cef::RV_CANCEL
}

unsafe extern "C" fn resource_response(
    _this: *mut cef::cef_resource_request_handler_t,
    browser: *mut cef::cef_browser_t,
    frame: *mut cef::cef_frame_t,
    request: *mut cef::cef_request_t,
    response: *mut cef::cef_response_t,
) -> c_int {
    // SAFETY: references ours.
    unsafe {
        let _browser = Ref::adopt(browser);
        let _frame = Ref::adopt(frame);
        let (Some(request), Some(response)) = (Ref::adopt(request), Ref::adopt(response)) else {
            return 0;
        };
        let (request, response) = (request.ptr(), response.ptr());
        let kind = call!(request.get_resource_type());
        if kind != cef::RT_MAIN_FRAME && kind != cef::RT_SUB_FRAME {
            return 0;
        }
        let map = (cef::lib().cef_string_multimap_alloc)();
        call!(response.get_header_map(map));
        let mut headers = Vec::new();
        for i in 0..(cef::lib().cef_string_multimap_size)(map) {
            let mut key: cef::cef_string_t = zeroed();
            let mut value: cef::cef_string_t = zeroed();
            (cef::lib().cef_string_multimap_key)(map, i, &mut key);
            (cef::lib().cef_string_multimap_value)(map, i, &mut value);
            headers.push((cef::read(&key), cef::read(&value)));
            (cef::lib().cef_string_utf16_clear)(&mut key);
            (cef::lib().cef_string_utf16_clear)(&mut value);
        }
        (cef::lib().cef_string_multimap_free)(map);
        tell(FromHelper::Response {
            url: cef::take(call!(request.get_url())),
            status: call!(response.get_status()),
            headers,
        });
    }
    0
}

unsafe extern "C" fn resource_done(
    _this: *mut cef::cef_resource_request_handler_t,
    browser: *mut cef::cef_browser_t,
    frame: *mut cef::cef_frame_t,
    request: *mut cef::cef_request_t,
    response: *mut cef::cef_response_t,
    _status: cef::cef_urlrequest_status_t,
    _received: i64,
) {
    // SAFETY: references ours.
    unsafe {
        let _browser = Ref::adopt(browser);
        let _frame = Ref::adopt(frame);
        let (Some(request), Some(response)) = (Ref::adopt(request), Ref::adopt(response)) else {
            return;
        };
        let (request, response) = (request.ptr(), response.ptr());
        let (status, code) = (call!(response.get_status()), call!(response.get_error()));
        // Every request ends here: only of the few that failed is more read.
        if status >= 400 || code != 0 {
            let url = cef::take(call!(request.get_url()));
            if let Some(missed) = crate::missed(&url, status, code) {
                tell(missed)
            }
        }
    }
}

struct Requests {
    resources: Ref<cef::cef_resource_request_handler_t>,
}

/// The same rules for a request that no frame makes, as a shared worker's.
unsafe extern "C" fn frameless_request_handler(
    this: *mut cef::cef_request_context_handler_t,
    browser: *mut cef::cef_browser_t,
    frame: *mut cef::cef_frame_t,
    request: *mut cef::cef_request_t,
    _navigation: c_int,
    _download: c_int,
    _initiator: *const cef::cef_string_t,
    _disable_default: *mut c_int,
) -> *mut cef::cef_resource_request_handler_t {
    // SAFETY: `this` is the handler made in `context_handler`; references ours.
    unsafe {
        let _browser = Ref::adopt(browser);
        let _frame = Ref::adopt(frame);
        let _request = Ref::adopt(request);
        Object::<cef::cef_request_context_handler_t, Requests>::data(this)
            .resources
            .clone()
            .into_raw()
    }
}

unsafe extern "C" fn resource_request_handler(
    this: *mut cef::cef_request_handler_t,
    browser: *mut cef::cef_browser_t,
    frame: *mut cef::cef_frame_t,
    request: *mut cef::cef_request_t,
    _navigation: c_int,
    _download: c_int,
    _initiator: *const cef::cef_string_t,
    _disable_default: *mut c_int,
) -> *mut cef::cef_resource_request_handler_t {
    // SAFETY: `this` is the handler made in `request_handler`; references ours.
    unsafe {
        let _browser = Ref::adopt(browser);
        let _frame = Ref::adopt(frame);
        let _request = Ref::adopt(request);
        Object::<cef::cef_request_handler_t, Requests>::data(this)
            .resources
            .clone()
            .into_raw()
    }
}

/// Whether a frame lies inside the player's own, which is the main frame's
/// one child.
///
/// # Safety
/// `frame` is a live frame.
pub(crate) unsafe fn nested(frame: *mut cef::cef_frame_t) -> bool {
    // SAFETY: by the caller's promise; the parent's reference is ours.
    unsafe {
        Ref::adopt(call!(frame.get_parent())).is_some_and(|parent| {
            let parent = parent.ptr();
            call!(parent.is_main()) == 0
        })
    }
}

/// Whether a frame of a player is kept from `url`, as `before_browse` says
/// it: the player's own frame stays at its provider, the frames inside it
/// go where its requests may. The app hears that the player's frame did not
/// load, since a player refused at its first address never will.
///
/// # Safety
/// `frame` is a live frame below the main one.
unsafe fn player_browse(src: &str, frame: *mut cef::cef_frame_t, url: String) -> c_int {
    // SAFETY: by the caller's promise.
    let own = unsafe { !nested(frame) };
    let goes = if own {
        player::stays(src, &url)
    } else {
        player::fetches(&url)
    };
    if goes {
        return 0;
    }
    if own {
        tell(FromHelper::Failed {
            url: src.into(),
            code: -20,
            text: "the player left its provider".into(),
        });
    }
    tell(FromHelper::Refused {
        what: "navigation".into(),
        url,
    });
    1
}

/// A new window the page asked for: none opens. The app hears of the address
/// when a player's page opened it on a press of the person's.
pub(crate) fn new_window(what: &str, url: String, gesture: bool) {
    let web = url.starts_with("https://") && player::fetches(&url);
    tell(if web && gesture && player_shown().is_some() {
        FromHelper::Popup { url }
    } else {
        FromHelper::Refused {
            what: what.into(),
            url,
        }
    });
}

unsafe extern "C" fn before_browse(
    _this: *mut cef::cef_request_handler_t,
    browser: *mut cef::cef_browser_t,
    frame: *mut cef::cef_frame_t,
    request: *mut cef::cef_request_t,
    _gesture: c_int,
    _redirect: c_int,
) -> c_int {
    // SAFETY: references ours.
    unsafe {
        let _browser = Ref::adopt(browser);
        let (Some(frame), Some(request)) = (Ref::adopt(frame), Ref::adopt(request)) else {
            return 1;
        };
        let (frame, request) = (frame.ptr(), request.ptr());
        let url = cef::take(call!(request.get_url()));
        if call!(frame.is_main()) == 0 {
            if let Some(src) = player_shown() {
                return player_browse(&src, frame, url);
            }
            // What the activity frames itself is held by the server's headers.
            let stays = nested(frame)
                || state()
                    .open
                    .lock()
                    .unwrap()
                    .as_ref()
                    .is_some_and(|open| apart::stays(open, &url));
            if stays {
                return 0;
            }
            tell(FromHelper::Refused {
                what: "navigation".into(),
                url,
            });
            return 1;
        }
        let allowed = state()
            .open
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|o| url == page(&o.origin));
        if allowed {
            return 0;
        }
        tell(FromHelper::Refused {
            what: "navigation".into(),
            url,
        });
    }
    1
}

unsafe extern "C" fn open_from_tab(
    _this: *mut cef::cef_request_handler_t,
    browser: *mut cef::cef_browser_t,
    frame: *mut cef::cef_frame_t,
    url: *const cef::cef_string_t,
    _disposition: cef::cef_window_open_disposition_t,
    gesture: c_int,
) -> c_int {
    // SAFETY: references ours, url lent.
    unsafe {
        let _browser = Ref::adopt(browser);
        let _frame = Ref::adopt(frame);
        new_window("new tab", cef::read(url), gesture != 0);
    }
    1
}

unsafe extern "C" fn certificate_error(
    _this: *mut cef::cef_request_handler_t,
    browser: *mut cef::cef_browser_t,
    code: cef::cef_errorcode_t,
    url: *const cef::cef_string_t,
    info: *mut cef::cef_sslinfo_t,
    callback: *mut cef::cef_callback_t,
) -> c_int {
    // SAFETY: references ours, url lent.
    unsafe {
        let _browser = Ref::adopt(browser);
        let _info = Ref::adopt(info);
        let _callback = Ref::adopt(callback);
        tell(FromHelper::Refused {
            what: format!("certificate {code}"),
            url: cef::read(url),
        });
    }
    0
}

unsafe extern "C" fn render_terminated(
    _this: *mut cef::cef_request_handler_t,
    browser: *mut cef::cef_browser_t,
    status: cef::cef_termination_status_t,
    _code: c_int,
    _text: *const cef::cef_string_t,
) {
    // SAFETY: the reference is ours.
    let _browser = unsafe { Ref::adopt(browser) };
    // Unsigned on Linux, signed on Windows.
    #[allow(clippy::unnecessary_cast)]
    tell(FromHelper::Crashed {
        status: status as i32,
    });
}

/// What the helper answers, refuses and hears of single requests.
fn resources() -> Ref<cef::cef_resource_request_handler_t> {
    let mut resources: cef::cef_resource_request_handler_t = zeroed();
    resources.on_before_resource_load = Some(before_resource_load);
    resources.get_resource_handler = Some(resource_handler_for);
    resources.on_resource_response = Some(resource_response);
    resources.on_resource_load_complete = Some(resource_done);
    Object::create(resources, ())
}

/// The page's context handler, for the requests that reach no browser's.
pub(crate) fn context_handler() -> Ref<cef::cef_request_context_handler_t> {
    let mut cef: cef::cef_request_context_handler_t = zeroed();
    cef.get_resource_request_handler = Some(frameless_request_handler);
    let resources = resources();
    Object::create(cef, Requests { resources })
}

/// The browser's request handler: navigation rules and the host page.
pub(crate) fn request_handler() -> Ref<cef::cef_request_handler_t> {
    let resources = resources();
    let mut cef: cef::cef_request_handler_t = zeroed();
    cef.on_before_browse = Some(before_browse);
    cef.on_open_urlfrom_tab = Some(open_from_tab);
    cef.get_resource_request_handler = Some(resource_request_handler);
    cef.on_certificate_error = Some(certificate_error);
    cef.on_render_process_terminated = Some(render_terminated);
    Object::create(cef, Requests { resources })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_gets_nothing_of_the_host_but_the_test_page_the_app_shows() {
        let shows = |src: &str| Open {
            origin: "https://chat.test".into(),
            src: src.into(),
            ..Default::default()
        };
        let test = "https://chat.test/_stellarr/host/test.html";
        let host = "https://chat.test/_stellarr/host/host.js";
        let activity = shows("https://chat.test/_activity/key/index.html");
        assert!(answers(&activity, true, host));
        for url in [host, test, &activity.src] {
            assert!(!answers(&activity, false, url), "{url}");
        }
        assert!(answers(&shows(test), false, &format!("{test}#stellarr=1")));
        assert!(!answers(&shows(test), false, host));
    }

    #[test]
    fn an_activity_with_an_origin_of_its_own_is_the_only_one_framed() {
        let mut open = Open {
            origin: "https://chat.test".into(),
            src: "https://a1.act.chat.test/index.html".into(),
            pass: Some(Box::new(wire::Pass {
                name: "n".into(),
                value: "v".into(),
            })),
            ..Default::default()
        };
        let of = |open: &Open, name: &str| {
            headers(open)
                .into_iter()
                .find(|(n, _)| *n == name)
                .map(|(_, value)| value)
        };
        let policy = of(&open, "Content-Security-Policy").unwrap();
        assert!(
            policy.contains("; frame-src https://a1.act.chat.test/; "),
            "{policy}"
        );
        assert_eq!(of(&open, "Origin-Agent-Cluster").as_deref(), Some("?1"));
        for main in [false, true] {
            assert!(!answers(
                &open,
                main,
                "https://a1.act.chat.test/_stellarr/host/bridge"
            ));
        }
        open.pass = None;
        assert_eq!(of(&open, "Origin-Agent-Cluster"), None);
    }
}
