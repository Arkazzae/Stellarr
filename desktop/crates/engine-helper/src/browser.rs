//! The browser: CEF's handlers for one windowless view, locked down to the
//! host page, and the app's input applied to it on the UI thread.
//!
//! Every object CEF passes to a handler (other than the handler itself)
//! arrives with a reference the handler owns; each one is adopted into a
//! [`Ref`] at the top so it is released however the handler returns.

use crate::cef::{self, Object, Ref, Text, call, lib, zeroed};
use crate::note;
use crate::{apart, host, player, state, tell, watchdog};
use std::collections::HashMap;
use std::ffi::{c_int, c_void};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{LazyLock, Mutex};
#[cfg(not(target_os = "macos"))]
use stellarr_engine::wire::KeyKind;
use stellarr_engine::wire::{self, FromHelper, Pointer, Rect, ToHelper, Touch};

mod inject;
#[cfg(target_os = "macos")]
mod macos;
mod popup;

type Job = Box<dyn FnOnce() + Send>;

unsafe extern "C" fn execute(this: *mut cef::cef_task_t) {
    // SAFETY: CEF runs a task we made with `task`.
    let job = unsafe { Object::<cef::cef_task_t, Mutex<Option<Job>>>::data(this) }
        .lock()
        .unwrap()
        .take();
    if let Some(job) = job {
        job();
    }
}

/// A task that runs `job` once.
pub(crate) fn task(job: Job) -> Ref<cef::cef_task_t> {
    let mut cef: cef::cef_task_t = zeroed();
    cef.execute = Some(execute);
    Object::create(cef, Mutex::new(Some(job)))
}

// --- The application: switches and the moment the engine is ready. ---

unsafe extern "C" fn before_command_line(
    _this: *mut cef::cef_app_t,
    process_type: *const cef::cef_string_t,
    command_line: *mut cef::cef_command_line_t,
) {
    // SAFETY: CEF lends the type and hands us a reference to the line.
    unsafe {
        let Some(line) = Ref::adopt(command_line) else {
            return;
        };
        // Only the browser process: CEF copies what it needs to its children.
        if !cef::read(process_type).is_empty() {
            return;
        }
        let Some(state) = crate::STATE.get() else {
            return;
        };
        let line = line.ptr();
        for switch in &state.switches {
            match switch.split_once('=') {
                Some((name, value)) => {
                    let list = matches!(name, "enable-features" | "disable-features");
                    let name = Text::new(name);
                    let mut value = value.to_owned();
                    // One list each, which the last would replace; CEF has put
                    // features of its own on them.
                    if list {
                        let has = cef::take(call!(line.get_switch_value(&name.cef())));
                        if !has.is_empty() {
                            value = format!("{has},{value}");
                        }
                    }
                    let value = Text::new(&value);
                    call!(line.append_switch_with_value(&name.cef(), &value.cef()));
                }
                None => {
                    let name = Text::new(switch);
                    call!(line.append_switch(&name.cef()));
                }
            }
        }
    }
}

unsafe extern "C" fn context_initialized(_this: *mut cef::cef_browser_process_handler_t) {
    crate::start_reading();
}

/// Tells every child process where the engine is: a sandboxed renderer on
/// Windows starts with only a few of this process's environment variables,
/// so `STELLARR_ENGINE_DIR` does not reach it. On macOS also that it needs no
/// sandbox, when the app wants none; without that word a process that has none
/// ends.
unsafe extern "C" fn before_child_launch(
    _this: *mut cef::cef_browser_process_handler_t,
    command_line: *mut cef::cef_command_line_t,
) {
    // SAFETY: CEF hands us a reference to the child's line for this call.
    unsafe {
        let Some(line) = Ref::adopt(command_line) else {
            return;
        };
        let Some(state) = crate::STATE.get() else {
            return;
        };
        let name = Text::new("stellarr-engine");
        let value = Text::new(&state.engine.display().to_string());
        let line = line.ptr();
        call!(line.append_switch_with_value(&name.cef(), &value.cef()));
        if cfg!(target_os = "macos") && !state.sandbox {
            let name = Text::new(crate::WITHOUT_SANDBOX.trim_start_matches('-'));
            call!(line.append_switch(&name.cef()));
        }
    }
}

unsafe extern "C" fn browser_process_handler(
    this: *mut cef::cef_app_t,
) -> *mut cef::cef_browser_process_handler_t {
    // SAFETY: `this` is the app made in `app`.
    unsafe { Object::<cef::cef_app_t, App>::data(this) }
        .browser
        .clone()
        .into_raw()
}

struct App {
    browser: Ref<cef::cef_browser_process_handler_t>,
}

/// The application object every process of the helper hands to CEF.
pub(crate) fn app() -> Ref<cef::cef_app_t> {
    let mut handler: cef::cef_browser_process_handler_t = zeroed();
    handler.on_context_initialized = Some(context_initialized);
    handler.on_before_child_process_launch = Some(before_child_launch);
    let browser = Object::create(handler, ());
    let mut cef: cef::cef_app_t = zeroed();
    cef.on_before_command_line_processing = Some(before_command_line);
    cef.get_browser_process_handler = Some(browser_process_handler);
    Object::create(cef, App { browser })
}

// --- The client and its handlers. ---

struct Handlers {
    render: Ref<cef::cef_render_handler_t>,
    life_span: Ref<cef::cef_life_span_handler_t>,
    load: Ref<cef::cef_load_handler_t>,
    display: Ref<cef::cef_display_handler_t>,
    request: Ref<cef::cef_request_handler_t>,
    permission: Ref<cef::cef_permission_handler_t>,
    download: Ref<cef::cef_download_handler_t>,
    audio: Ref<cef::cef_audio_handler_t>,
    context_menu: Ref<cef::cef_context_menu_handler_t>,
    dialog: Ref<cef::cef_dialog_handler_t>,
    jsdialog: Ref<cef::cef_jsdialog_handler_t>,
    drag: Ref<cef::cef_drag_handler_t>,
    focus: Ref<cef::cef_focus_handler_t>,
}

macro_rules! getter {
    ($name:ident, $field:ident, $t:ty) => {
        unsafe extern "C" fn $name(this: *mut cef::cef_client_t) -> *mut $t {
            // SAFETY: `this` is the client made in `client`.
            unsafe { Object::<cef::cef_client_t, Handlers>::data(this) }
                .$field
                .clone()
                .into_raw()
        }
    };
}
getter!(render_handler, render, cef::cef_render_handler_t);
getter!(life_span_handler, life_span, cef::cef_life_span_handler_t);
getter!(load_handler, load, cef::cef_load_handler_t);
getter!(display_handler, display, cef::cef_display_handler_t);
getter!(request_handler, request, cef::cef_request_handler_t);
getter!(
    permission_handler,
    permission,
    cef::cef_permission_handler_t
);
getter!(download_handler, download, cef::cef_download_handler_t);
getter!(audio_handler, audio, cef::cef_audio_handler_t);
getter!(
    context_menu_handler,
    context_menu,
    cef::cef_context_menu_handler_t
);
getter!(dialog_handler, dialog, cef::cef_dialog_handler_t);
getter!(jsdialog_handler, jsdialog, cef::cef_jsdialog_handler_t);
getter!(drag_handler, drag, cef::cef_drag_handler_t);
getter!(focus_handler, focus, cef::cef_focus_handler_t);

fn client() -> Ref<cef::cef_client_t> {
    let handlers = Handlers {
        render: render(),
        life_span: life_span(),
        load: load(),
        display: display(),
        request: host::request_handler(),
        permission: permission(),
        download: download(),
        audio: audio(),
        context_menu: context_menu(),
        dialog: dialog(),
        jsdialog: jsdialog(),
        drag: drag(),
        focus: focus(),
    };
    let mut cef: cef::cef_client_t = zeroed();
    cef.get_render_handler = Some(render_handler);
    cef.get_life_span_handler = Some(life_span_handler);
    cef.get_load_handler = Some(load_handler);
    cef.get_display_handler = Some(display_handler);
    cef.get_request_handler = Some(request_handler);
    cef.get_permission_handler = Some(permission_handler);
    cef.get_download_handler = Some(download_handler);
    cef.get_audio_handler = Some(audio_handler);
    cef.get_context_menu_handler = Some(context_menu_handler);
    cef.get_dialog_handler = Some(dialog_handler);
    cef.get_jsdialog_handler = Some(jsdialog_handler);
    cef.get_drag_handler = Some(drag_handler);
    cef.get_focus_handler = Some(focus_handler);
    Object::create(cef, handlers)
}

// Render: the view's size and scale, and its pictures.

unsafe extern "C" fn view_rect(
    _this: *mut cef::cef_render_handler_t,
    browser: *mut cef::cef_browser_t,
    rect: *mut cef::cef_rect_t,
) {
    // SAFETY: CEF hands us the browser's reference and a rect to fill.
    unsafe {
        let _browser = Ref::adopt(browser);
        let (width, height) = state().view.lock().unwrap().logical();
        *rect = cef::cef_rect_t {
            x: 0,
            y: 0,
            width,
            height: watchdog::height(height),
        };
    }
}

unsafe extern "C" fn screen_info(
    _this: *mut cef::cef_render_handler_t,
    browser: *mut cef::cef_browser_t,
    info: *mut cef::cef_screen_info_t,
) -> c_int {
    // SAFETY: as in view_rect; CEF set the struct's size.
    unsafe {
        let _browser = Ref::adopt(browser);
        let view = *state().view.lock().unwrap();
        let (width, height) = view.logical();
        let info = &mut *info;
        info.device_scale_factor = view.scale;
        info.depth = 24;
        info.depth_per_component = 8;
        info.rect = cef::cef_rect_t {
            x: 0,
            y: 0,
            width,
            height,
        };
        info.available_rect = info.rect;
    }
    1
}

unsafe extern "C" fn paint(
    _this: *mut cef::cef_render_handler_t,
    browser: *mut cef::cef_browser_t,
    kind: cef::cef_paint_element_type_t,
    count: usize,
    rects: *const cef::cef_rect_t,
    buffer: *const c_void,
    width: c_int,
    height: c_int,
) {
    // SAFETY: CEF lends `count` rects and a `width * height * 4` BGRA buffer
    // for the duration of the call.
    unsafe {
        let _browser = Ref::adopt(browser);
        // A `<select>` list or the like goes over the view's picture.
        let list = kind == cef::PET_POPUP;
        if !list && !watchdog::painted() {
            return;
        }
        let (width, height) = (width.max(0) as u32, height.max(0) as u32);
        let dirty = if !list && watchdog::whole() {
            Rect::new(0, 0, width, height)
        } else {
            std::slice::from_raw_parts(rects, count)
                .iter()
                .map(|r| {
                    Rect::new(
                        r.x.max(0) as u32,
                        r.y.max(0) as u32,
                        r.width.max(0) as u32,
                        r.height.max(0) as u32,
                    )
                })
                .fold(Rect::default(), Rect::union)
        };
        let scale = state().view.lock().unwrap().scale;
        let composed = popup::paint(
            list,
            buffer.cast(),
            (width, height),
            dirty,
            scale,
            |pixels, width, height, dirty| publish(pixels.as_ptr(), width, height, dirty),
        );
        if composed.is_none() && !list {
            publish(buffer.cast(), width, height, dirty)
        }
    }
}

/// Shares a whole BGRA picture whose `dirty` part changed with the app.
///
/// # Safety
/// `source` must be valid for reads of `width * 4 * height` bytes.
unsafe fn publish(source: *const u8, width: u32, height: u32, dirty: Rect) {
    // SAFETY: forwarded from the caller.
    let painted = unsafe {
        state()
            .publisher
            .lock()
            .unwrap()
            .paint(source, width as usize * 4, width, height, dirty)
    };
    match painted {
        Ok(Some((slot, dirty))) => tell(FromHelper::Frame {
            slot,
            width,
            height,
            dirty,
        }),
        Ok(None) if host::tested() => note(0, wire::HELD.into()),
        Ok(None) => {}
        Err(e) => note(4, format!("picture not shared: {e}")),
    }
}

unsafe extern "C" fn popup_show(
    _this: *mut cef::cef_render_handler_t,
    browser: *mut cef::cef_browser_t,
    show: c_int,
) {
    // SAFETY: the browser's reference is ours.
    let _browser = unsafe { Ref::adopt(browser) };
    popup::show(show != 0);
    invalidate();
}

unsafe extern "C" fn popup_size(
    _this: *mut cef::cef_render_handler_t,
    browser: *mut cef::cef_browser_t,
    rect: *const cef::cef_rect_t,
) {
    // SAFETY: the browser's reference is ours; CEF lends the rect.
    unsafe {
        let _browser = Ref::adopt(browser);
        if let Some(rect) = rect.as_ref() {
            popup::size(rect)
        }
    }
}

unsafe extern "C" fn start_dragging(
    _this: *mut cef::cef_render_handler_t,
    browser: *mut cef::cef_browser_t,
    data: *mut cef::cef_drag_data_t,
    _ops: cef::cef_drag_operations_mask_t,
    _x: c_int,
    _y: c_int,
) -> c_int {
    // SAFETY: both references are ours.
    unsafe {
        let _browser = Ref::adopt(browser);
        let _data = Ref::adopt(data);
    }
    // Dragging out of the view is not offered; the page sees it end.
    0
}

fn render() -> Ref<cef::cef_render_handler_t> {
    let mut cef: cef::cef_render_handler_t = zeroed();
    cef.get_view_rect = Some(view_rect);
    cef.get_screen_info = Some(screen_info);
    cef.on_paint = Some(paint);
    cef.on_popup_show = Some(popup_show);
    cef.on_popup_size = Some(popup_size);
    cef.start_dragging = Some(start_dragging);
    Object::create(cef, ())
}

// Life span: one browser, no popups.

unsafe extern "C" fn before_popup(
    _this: *mut cef::cef_life_span_handler_t,
    browser: *mut cef::cef_browser_t,
    frame: *mut cef::cef_frame_t,
    _popup_id: c_int,
    target_url: *const cef::cef_string_t,
    _target_frame_name: *const cef::cef_string_t,
    _disposition: cef::cef_window_open_disposition_t,
    user_gesture: c_int,
    _features: *const cef::cef_popup_features_t,
    _window_info: *mut cef::cef_window_info_t,
    _client: *mut *mut cef::cef_client_t,
    _settings: *mut cef::cef_browser_settings_t,
    _extra_info: *mut *mut cef::cef_dictionary_value_t,
    _no_javascript_access: *mut c_int,
) -> c_int {
    // SAFETY: references ours, the address lent.
    unsafe {
        let _browser = Ref::adopt(browser);
        let _frame = Ref::adopt(frame);
        host::new_window("popup", cef::read(target_url), user_gesture != 0);
    }
    1
}

unsafe extern "C" fn after_created(
    _this: *mut cef::cef_life_span_handler_t,
    browser: *mut cef::cef_browser_t,
) {
    // SAFETY: the reference is ours and is kept until the browser closes.
    *state().browser.lock().unwrap() = unsafe { Ref::adopt(browser) };
    inject::attach();
    watchdog::watch();
}

unsafe extern "C" fn before_close(
    _this: *mut cef::cef_life_span_handler_t,
    browser: *mut cef::cef_browser_t,
) {
    // SAFETY: the reference is ours.
    let _browser = unsafe { Ref::adopt(browser) };
    inject::detach();
    state().browser.lock().unwrap().take();
    // SAFETY: on the UI thread, inside the message loop.
    unsafe { (lib().cef_quit_message_loop)() };
}

fn life_span() -> Ref<cef::cef_life_span_handler_t> {
    let mut cef: cef::cef_life_span_handler_t = zeroed();
    cef.on_before_popup = Some(before_popup);
    cef.on_after_created = Some(after_created);
    cef.on_before_close = Some(before_close);
    Object::create(cef, ())
}

// Load: what arrived and what failed.

unsafe fn frame_url(frame: *mut cef::cef_frame_t) -> (String, bool) {
    // SAFETY: a live frame of ours.
    unsafe {
        (
            cef::take(call!(frame.get_url())),
            call!(frame.is_main()) != 0,
        )
    }
}

unsafe extern "C" fn load_end(
    _this: *mut cef::cef_load_handler_t,
    browser: *mut cef::cef_browser_t,
    frame: *mut cef::cef_frame_t,
    status: c_int,
) {
    watchdog::watch();
    // SAFETY: references ours.
    unsafe {
        let _browser = Ref::adopt(browser);
        let Some(frame) = Ref::adopt(frame) else {
            return;
        };
        let (url, main) = frame_url(frame.ptr());
        tell(FromHelper::Loaded { url, status, main });
    }
}

unsafe extern "C" fn load_error(
    _this: *mut cef::cef_load_handler_t,
    browser: *mut cef::cef_browser_t,
    frame: *mut cef::cef_frame_t,
    code: cef::cef_errorcode_t,
    text: *const cef::cef_string_t,
    url: *const cef::cef_string_t,
) {
    // SAFETY: references ours, strings lent.
    unsafe {
        let _browser = Ref::adopt(browser);
        let frame = Ref::adopt(frame);
        let mut url = cef::read(url);
        if let Some(player) = host::player_shown() {
            // What fails inside the player is its provider's to show, and a
            // load cut short for the next one is no failure.
            let nested = frame.as_ref().is_none_or(|f| host::nested(f.ptr()));
            if nested || code == cef::ERR_ABORTED {
                return;
            }
            url = player;
        }
        tell(FromHelper::Failed {
            url,
            code,
            text: cef::read(text),
        });
    }
}

fn load() -> Ref<cef::cef_load_handler_t> {
    let mut cef: cef::cef_load_handler_t = zeroed();
    cef.on_load_end = Some(load_end);
    cef.on_load_error = Some(load_error);
    Object::create(cef, ())
}

// Display: cursor, console, full screen.

unsafe extern "C" fn cursor_change(
    _this: *mut cef::cef_display_handler_t,
    browser: *mut cef::cef_browser_t,
    _cursor: cef::cef_cursor_handle_t,
    kind: cef::cef_cursor_type_t,
    _custom: *const cef::cef_cursor_info_t,
) -> c_int {
    // SAFETY: the reference is ours.
    let _browser = unsafe { Ref::adopt(browser) };
    // Unsigned on Linux, signed on Windows.
    #[allow(clippy::unnecessary_cast)]
    tell(FromHelper::Cursor(kind as u32));
    1
}

unsafe extern "C" fn console_message(
    _this: *mut cef::cef_display_handler_t,
    browser: *mut cef::cef_browser_t,
    level: cef::cef_log_severity_t,
    message: *const cef::cef_string_t,
    source: *const cef::cef_string_t,
    line: c_int,
) -> c_int {
    // SAFETY: the reference is ours, strings lent.
    unsafe {
        let _browser = Ref::adopt(browser);
        // Unsigned on Linux, signed on Windows.
        #[allow(clippy::unnecessary_cast)]
        tell(FromHelper::Console {
            level: level as i32,
            source: cef::read(source),
            line,
            text: cef::read(message),
        });
    }
    1
}

unsafe extern "C" fn fullscreen_change(
    _this: *mut cef::cef_display_handler_t,
    browser: *mut cef::cef_browser_t,
    fullscreen: c_int,
) {
    // SAFETY: the reference is ours.
    let _browser = unsafe { Ref::adopt(browser) };
    tell(FromHelper::Fullscreen(fullscreen != 0));
}

fn display() -> Ref<cef::cef_display_handler_t> {
    let mut cef: cef::cef_display_handler_t = zeroed();
    cef.on_cursor_change = Some(cursor_change);
    cef.on_console_message = Some(console_message);
    cef.on_fullscreen_mode_change = Some(fullscreen_change);
    Object::create(cef, ())
}

// Permissions: denied, but pointer lock for a release that declares it.

unsafe extern "C" fn media_access(
    _this: *mut cef::cef_permission_handler_t,
    browser: *mut cef::cef_browser_t,
    frame: *mut cef::cef_frame_t,
    origin: *const cef::cef_string_t,
    requested: u32,
    callback: *mut cef::cef_media_access_callback_t,
) -> c_int {
    // SAFETY: references ours, origin lent.
    unsafe {
        let _browser = Ref::adopt(browser);
        let _frame = Ref::adopt(frame);
        tell(FromHelper::Denied {
            what: format!("media {requested:#x}"),
            origin: cef::read(origin),
        });
        if let Some(callback) = Ref::adopt(callback) {
            let callback = callback.ptr();
            call!(callback.cancel());
        }
    }
    1
}

unsafe extern "C" fn permission_prompt(
    _this: *mut cef::cef_permission_handler_t,
    browser: *mut cef::cef_browser_t,
    _prompt: u64,
    origin: *const cef::cef_string_t,
    requested: u32,
    callback: *mut cef::cef_permission_prompt_callback_t,
) -> c_int {
    // Unsigned on Linux, signed on Windows.
    #[allow(clippy::unnecessary_cast)]
    let pointer_lock = requested == cef::CEF_PERMISSION_TYPE_POINTER_LOCK as u32
        && state()
            .open
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|o| o.permissions.iter().any(|p| p == "input.pointerLock"));
    // SAFETY: references ours, origin lent.
    unsafe {
        let _browser = Ref::adopt(browser);
        let what = format!("permission {requested:#x}");
        if pointer_lock {
            note(2, format!("granted pointer lock to {}", cef::read(origin)));
        } else {
            tell(FromHelper::Denied {
                what,
                origin: cef::read(origin),
            });
        }
        if let Some(callback) = Ref::adopt(callback) {
            let callback = callback.ptr();
            call!(callback.cont(if pointer_lock {
                cef::CEF_PERMISSION_RESULT_ACCEPT
            } else {
                cef::CEF_PERMISSION_RESULT_DENY
            }));
        }
    }
    1
}

fn permission() -> Ref<cef::cef_permission_handler_t> {
    let mut cef: cef::cef_permission_handler_t = zeroed();
    cef.on_request_media_access_permission = Some(media_access);
    cef.on_show_permission_prompt = Some(permission_prompt);
    Object::create(cef, ())
}

// Downloads: reported to the app, and saved in the folder it named, if any.
// Nothing the engine saves is ever opened.

/// Downloads under way by CEF's id, with the path each will have.
static SAVING: LazyLock<Mutex<HashMap<u32, PathBuf>>> = LazyLock::new(Default::default);

unsafe extern "C" fn before_download(
    _this: *mut cef::cef_download_handler_t,
    browser: *mut cef::cef_browser_t,
    item: *mut cef::cef_download_item_t,
    name: *const cef::cef_string_t,
    callback: *mut cef::cef_before_download_callback_t,
) -> c_int {
    // SAFETY: references ours, name lent.
    unsafe {
        let _browser = Ref::adopt(browser);
        let callback = Ref::adopt(callback);
        let Some(item) = Ref::adopt(item) else {
            return 0;
        };
        let item = item.ptr();
        let suggested = cef::read(name);
        tell(FromHelper::Download {
            url: cef::take(call!(item.get_url())),
            name: suggested.clone(),
            mime: cef::take(call!(item.get_mime_type())),
        });
        let folder = state()
            .open
            .lock()
            .unwrap()
            .as_ref()
            .map(|o| o.downloads.clone())
            .unwrap_or_default();
        // Not handled: the windowless (Alloy) browser cancels it.
        let Some(callback) = callback.filter(|_| !folder.is_empty()) else {
            return 0;
        };
        let folder = Path::new(&folder);
        if let Err(e) = std::fs::create_dir_all(folder) {
            note(3, format!("download not saved: {e}"));
            return 0;
        }
        let mut saving = SAVING.lock().unwrap();
        let name = stellarr_downloads::safe_name(&suggested, "");
        let Some(path) = stellarr_downloads::free_path(folder, &name, |p| {
            saving.values().any(|taken| taken == p)
        }) else {
            note(3, format!("download not saved: no free name for {name}"));
            return 0;
        };
        saving.insert(call!(item.get_id()), path.clone());
        drop(saving);
        let path = Text::new(&path.to_string_lossy());
        let callback = callback.ptr();
        call!(callback.cont(&path.cef(), 0));
    }
    1
}

unsafe extern "C" fn download_updated(
    _this: *mut cef::cef_download_handler_t,
    browser: *mut cef::cef_browser_t,
    item: *mut cef::cef_download_item_t,
    callback: *mut cef::cef_download_item_callback_t,
) {
    // SAFETY: references ours.
    unsafe {
        let _browser = Ref::adopt(browser);
        let _callback = Ref::adopt(callback);
        let Some(item) = Ref::adopt(item) else {
            return;
        };
        let item = item.ptr();
        let id = call!(item.get_id());
        let complete = call!(item.is_complete()) != 0;
        let ended = call!(item.is_canceled()) != 0 || call!(item.is_interrupted()) != 0;
        if !complete && !ended {
            return;
        }
        // Each download is told about once, when it ends.
        let Some(planned) = SAVING.lock().unwrap().remove(&id) else {
            return;
        };
        if !complete {
            note(3, format!("download not saved: {}", planned.display()));
            return;
        }
        let saved = cef::take(call!(item.get_full_path()));
        let path = if saved.is_empty() {
            planned
        } else {
            PathBuf::from(saved)
        };
        stellarr_downloads::mark(&path);
        tell(FromHelper::Downloaded {
            name: path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            path: path.to_string_lossy().into_owned(),
        });
    }
}

unsafe extern "C" fn can_download(
    _this: *mut cef::cef_download_handler_t,
    browser: *mut cef::cef_browser_t,
    url: *const cef::cef_string_t,
    method: *const cef::cef_string_t,
) -> c_int {
    // SAFETY: the reference is ours, strings lent.
    unsafe {
        let _browser = Ref::adopt(browser);
        note(
            2,
            format!("download asked: {} {}", cef::read(method), cef::read(url)),
        );
    }
    // Let it reach `before_download`, which reports it and saves or cancels it.
    1
}

fn download() -> Ref<cef::cef_download_handler_t> {
    let mut cef: cef::cef_download_handler_t = zeroed();
    cef.can_download = Some(can_download);
    cef.on_before_download = Some(before_download);
    cef.on_download_updated = Some(download_updated);
    Object::create(cef, ())
}

// Audio: the page's sound as PCM for the app's mixer.

/// Channels of the running stream, as its start announced them.
static AUDIO_CHANNELS: AtomicU32 = AtomicU32::new(2);

unsafe extern "C" fn audio_parameters(
    _this: *mut cef::cef_audio_handler_t,
    browser: *mut cef::cef_browser_t,
    params: *mut cef::cef_audio_parameters_t,
) -> c_int {
    // SAFETY: reference ours; CEF set the struct's size.
    unsafe {
        let _browser = Ref::adopt(browser);
        let params = &mut *params;
        params.channel_layout = cef::CEF_CHANNEL_LAYOUT_STEREO;
        params.sample_rate = 48_000;
        params.frames_per_buffer = 480;
    }
    1
}

unsafe extern "C" fn audio_started(
    _this: *mut cef::cef_audio_handler_t,
    browser: *mut cef::cef_browser_t,
    params: *const cef::cef_audio_parameters_t,
    channels: c_int,
) {
    AUDIO_CHANNELS.store(channels.max(0) as u32, Ordering::Relaxed);
    // SAFETY: reference ours, parameters lent.
    unsafe {
        let _browser = Ref::adopt(browser);
        tell(FromHelper::AudioStart {
            rate: (*params).sample_rate.max(0) as u32,
            channels: channels.max(0) as u32,
        });
    }
}

unsafe extern "C" fn audio_packet(
    _this: *mut cef::cef_audio_handler_t,
    browser: *mut cef::cef_browser_t,
    data: *mut *const f32,
    frames: c_int,
    pts: i64,
) {
    // SAFETY: reference ours; `data` holds one plane of `frames` samples per
    // channel announced when the stream started.
    unsafe {
        let _browser = Ref::adopt(browser);
        let channels = AUDIO_CHANNELS.load(Ordering::Relaxed) as usize;
        let frames = frames.max(0) as usize;
        let planes: Vec<&[f32]> = (0..channels)
            .map(|c| std::slice::from_raw_parts(*data.add(c), frames))
            .collect();
        let mut samples = Vec::with_capacity(frames * channels);
        for i in 0..frames {
            for plane in &planes {
                samples.push(plane[i]);
            }
        }
        tell(FromHelper::Audio {
            pts,
            channels: channels as u32,
            samples,
        });
    }
}

unsafe extern "C" fn audio_stopped(
    _this: *mut cef::cef_audio_handler_t,
    browser: *mut cef::cef_browser_t,
) {
    // SAFETY: reference ours.
    let _browser = unsafe { Ref::adopt(browser) };
    tell(FromHelper::AudioStop);
}

unsafe extern "C" fn audio_error(
    _this: *mut cef::cef_audio_handler_t,
    browser: *mut cef::cef_browser_t,
    message: *const cef::cef_string_t,
) {
    // SAFETY: reference ours, message lent.
    unsafe {
        let _browser = Ref::adopt(browser);
        tell(FromHelper::Console {
            level: 4,
            source: "engine-audio".into(),
            line: 0,
            text: cef::read(message),
        });
    }
}

fn audio() -> Ref<cef::cef_audio_handler_t> {
    let mut cef: cef::cef_audio_handler_t = zeroed();
    cef.get_audio_parameters = Some(audio_parameters);
    cef.on_audio_stream_started = Some(audio_started);
    cef.on_audio_stream_packet = Some(audio_packet);
    cef.on_audio_stream_stopped = Some(audio_stopped);
    cef.on_audio_stream_error = Some(audio_error);
    Object::create(cef, ())
}

// No context menu, file dialogs, page dialogs or drops.

unsafe extern "C" fn before_context_menu(
    _this: *mut cef::cef_context_menu_handler_t,
    browser: *mut cef::cef_browser_t,
    frame: *mut cef::cef_frame_t,
    params: *mut cef::cef_context_menu_params_t,
    model: *mut cef::cef_menu_model_t,
) {
    // SAFETY: references ours.
    unsafe {
        let _browser = Ref::adopt(browser);
        let _frame = Ref::adopt(frame);
        let _params = Ref::adopt(params);
        if let Some(model) = Ref::adopt(model) {
            let model = model.ptr();
            call!(model.clear());
        }
    }
}

fn context_menu() -> Ref<cef::cef_context_menu_handler_t> {
    let mut cef: cef::cef_context_menu_handler_t = zeroed();
    cef.on_before_context_menu = Some(before_context_menu);
    Object::create(cef, ())
}

unsafe extern "C" fn file_dialog(
    _this: *mut cef::cef_dialog_handler_t,
    browser: *mut cef::cef_browser_t,
    _mode: cef::cef_file_dialog_mode_t,
    _title: *const cef::cef_string_t,
    _default_path: *const cef::cef_string_t,
    _filters: cef::cef_string_list_t,
    _extensions: cef::cef_string_list_t,
    _descriptions: cef::cef_string_list_t,
    callback: *mut cef::cef_file_dialog_callback_t,
) -> c_int {
    // SAFETY: references ours.
    unsafe {
        let _browser = Ref::adopt(browser);
        if let Some(callback) = Ref::adopt(callback) {
            let callback = callback.ptr();
            call!(callback.cancel());
        }
    }
    tell(FromHelper::Refused {
        what: "file dialog".into(),
        url: String::new(),
    });
    1
}

fn dialog() -> Ref<cef::cef_dialog_handler_t> {
    let mut cef: cef::cef_dialog_handler_t = zeroed();
    cef.on_file_dialog = Some(file_dialog);
    Object::create(cef, ())
}

unsafe extern "C" fn js_dialog(
    _this: *mut cef::cef_jsdialog_handler_t,
    browser: *mut cef::cef_browser_t,
    origin: *const cef::cef_string_t,
    _kind: cef::cef_jsdialog_type_t,
    _text: *const cef::cef_string_t,
    _prompt: *const cef::cef_string_t,
    callback: *mut cef::cef_jsdialog_callback_t,
    suppress: *mut c_int,
) -> c_int {
    // SAFETY: references ours, strings lent, `suppress` ours to set.
    unsafe {
        let _browser = Ref::adopt(browser);
        let _callback = Ref::adopt(callback);
        *suppress = 1;
        tell(FromHelper::Refused {
            what: "page dialog".into(),
            url: cef::read(origin),
        });
    }
    0
}

unsafe extern "C" fn before_unload(
    _this: *mut cef::cef_jsdialog_handler_t,
    browser: *mut cef::cef_browser_t,
    _text: *const cef::cef_string_t,
    _reload: c_int,
    callback: *mut cef::cef_jsdialog_callback_t,
) -> c_int {
    // SAFETY: references ours.
    unsafe {
        let _browser = Ref::adopt(browser);
        if let Some(callback) = Ref::adopt(callback) {
            let callback = callback.ptr();
            call!(callback.cont(1, std::ptr::null()));
        }
    }
    1
}

fn jsdialog() -> Ref<cef::cef_jsdialog_handler_t> {
    let mut cef: cef::cef_jsdialog_handler_t = zeroed();
    cef.on_jsdialog = Some(js_dialog);
    cef.on_before_unload_dialog = Some(before_unload);
    Object::create(cef, ())
}

unsafe extern "C" fn drag_enter(
    _this: *mut cef::cef_drag_handler_t,
    browser: *mut cef::cef_browser_t,
    data: *mut cef::cef_drag_data_t,
    _mask: cef::cef_drag_operations_mask_t,
) -> c_int {
    // SAFETY: references ours.
    unsafe {
        let _browser = Ref::adopt(browser);
        let _data = Ref::adopt(data);
    }
    1
}

fn drag() -> Ref<cef::cef_drag_handler_t> {
    let mut cef: cef::cef_drag_handler_t = zeroed();
    cef.on_drag_enter = Some(drag_enter);
    Object::create(cef, ())
}

// Focus: Tab past the page's last control, or Shift+Tab past its first,
// hands focus back to the app.

unsafe extern "C" fn take_focus(
    _this: *mut cef::cef_focus_handler_t,
    browser: *mut cef::cef_browser_t,
    next: c_int,
) {
    // SAFETY: the reference is ours.
    let _browser = unsafe { Ref::adopt(browser) };
    tell(FromHelper::TakeFocus { next: next != 0 });
}

fn focus() -> Ref<cef::cef_focus_handler_t> {
    let mut cef: cef::cef_focus_handler_t = zeroed();
    cef.on_take_focus = Some(take_focus);
    Object::create(cef, ())
}

// --- The app's messages, on the UI thread. ---

/// Whether the browser shows a video provider's player.
fn shows_player() -> bool {
    state()
        .open
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|o| o.player)
}

fn browser_host() -> Option<Ref<cef::cef_browser_host_t>> {
    let browser = state().browser.lock().unwrap().clone()?;
    let browser = browser.ptr();
    // SAFETY: a live browser; the host's reference is ours.
    unsafe { Ref::adopt(call!(browser.get_host())) }
}

/// Has the engine ask for the view's size again.
pub(crate) fn resized() {
    if let Some(host) = browser_host() {
        let host = host.ptr();
        // SAFETY: a live host on the UI thread.
        unsafe { call!(host.was_resized()) };
    }
}

/// Repaints the whole view, after the app gave back a slot it held.
pub(crate) fn invalidate() {
    if let Some(host) = browser_host() {
        let host = host.ptr();
        // SAFETY: a live host on the UI thread.
        unsafe { call!(host.invalidate(cef::PET_VIEW)) };
    }
}

pub(crate) fn close() {
    match browser_host() {
        Some(host) => {
            let host = host.ptr();
            // SAFETY: a live host on the UI thread.
            unsafe { call!(host.close_browser(1)) };
        }
        // SAFETY: on the UI thread, inside the message loop.
        None => unsafe { (lib().cef_quit_message_loop)() },
    }
}

fn create(open: wire::Open) {
    if state().browser.lock().unwrap().is_some() {
        return;
    }
    // An activity is told the app's language; a provider reads the browser's.
    let languages = Text::new(&match open.locale.as_str() {
        "" | "en" => "en".into(),
        own => format!("{own},en"),
    });
    let (player, src, pass) = (open.player, open.src.clone(), open.pass.clone());
    let (origin, url) = (open.origin.clone(), host::page(&open.origin));
    *state().open.lock().unwrap() = Some(open);
    // A context without a folder of its own: the page's cookies, storage,
    // history and caches stay in memory and go with the helper.
    let mut memory: cef::cef_request_context_settings_t = zeroed();
    memory.size = std::mem::size_of::<cef::cef_request_context_settings_t>();
    if player {
        memory.accept_language_list = languages.cef();
    }
    // SAFETY: on the UI thread after the engine's context exists; the
    // settings are lent for the call, the handler's reference goes to CEF and
    // the new context's is ours.
    let context = unsafe {
        Ref::adopt((lib().cef_request_context_create_context)(
            &memory,
            host::context_handler().into_raw(),
        ))
    };
    let Some(context) = context else {
        return not_created("the engine gave the page no context");
    };
    let Some(pass) = pass else {
        return browse(&url, context);
    };
    // SAFETY: a live context on the UI thread.
    unsafe { apart::frames_near(context.ptr(), &origin) };
    // SAFETY: a live context on the UI thread.
    if !unsafe { apart::without_service_workers(context.ptr(), &src) } {
        return not_created("the engine did not take the rule on service workers");
    }
    let kept = context.clone();
    // The activity's own frame loads by the cookie, so it is there first.
    let then = Box::new(move |set: bool| {
        if set {
            browse(&url, kept)
        } else {
            not_created("the engine did not take the activity's cookie")
        }
    });
    // SAFETY: a live context on the UI thread.
    unsafe { apart::admit(context.ptr(), &src, &pass, then) }
}

/// Makes the browser, which starts with the page at `url`.
fn browse(url: &str, context: Ref<cef::cef_request_context_t>) {
    let url = Text::new(url);
    let mut window: cef::cef_window_info_t = zeroed();
    window.size = std::mem::size_of::<cef::cef_window_info_t>();
    window.windowless_rendering_enabled = 1;
    window.runtime_style = cef::CEF_RUNTIME_STYLE_ALLOY;
    let mut settings: cef::cef_browser_settings_t = zeroed();
    settings.size = std::mem::size_of::<cef::cef_browser_settings_t>();
    settings.windowless_frame_rate = 60;
    settings.background_color = 0xff15_1327;
    // SAFETY: on the UI thread; the settings are lent for the call, the
    // client's and the context's references go to CEF.
    let created = unsafe {
        (lib().cef_browser_host_create_browser)(
            &window,
            client().into_raw(),
            &url.cef(),
            &settings,
            std::ptr::null_mut(),
            context.into_raw(),
        )
    };
    if created == 0 {
        not_created("the browser was not created");
    }
}

/// Tells the app that no page comes: no address goes with it.
fn not_created(why: &str) {
    tell(FromHelper::Failed {
        url: String::new(),
        code: -1,
        text: why.into(),
    });
}

fn mouse(x: i32, y: i32, modifiers: u32) -> cef::cef_mouse_event_t {
    let scale = state().view.lock().unwrap().scale;
    let (dx, dy) = popup::aim(x, y, scale);
    cef::cef_mouse_event_t {
        x: ((x + dx) as f32 / scale).round() as c_int,
        y: ((y + dy) as f32 / scale).round() as c_int,
        modifiers,
    }
}

/// The fingers on the page.
struct Fingers {
    /// How far each is moved, which is as far as its landing was: one that
    /// landed on a list belongs to the list wherever it goes.
    moved: [(i32, i32); 16],
    /// Those that are down, a bit each.
    down: u16,
    /// One went somewhere since the first of them landed.
    pushed: bool,
}

static FINGERS: Mutex<Fingers> = Mutex::new(Fingers {
    moved: [(0, 0); 16],
    down: 0,
    pushed: false,
});

/// A finger as the engine takes it. The engine makes of it what a browser
/// does: the page's touch and pointer events, a tap's click, scrolling, a
/// pinch and what holding still brings.
fn finger(number: u8, x: f32, y: f32, event: Touch) -> Option<cef::cef_touch_event_t> {
    let scale = state().view.lock().unwrap().scale;
    let mut fingers = FINGERS.lock().unwrap();
    let moved = fingers.moved.get_mut(usize::from(number))?;
    if event == Touch::Down {
        *moved = popup::aim(x.floor() as i32, y.floor() as i32, scale);
    }
    let (dx, dy) = *moved;
    match event {
        Touch::Down => {
            fingers.pushed &= fingers.down != 0;
            fingers.down |= 1u16 << number;
        }
        Touch::Move => fingers.pushed = true,
        Touch::Up | Touch::Cancel => fingers.down &= !(1u16 << number),
    }
    let (x, y) = ((x + dx as f32) / scale, (y + dy as f32) / scale);
    Some(touch(number, x, y, event))
}

/// A touch at a place in CSS pixels.
fn touch(number: u8, x: f32, y: f32, event: Touch) -> cef::cef_touch_event_t {
    let mut touch: cef::cef_touch_event_t = zeroed();
    touch.id = number.into();
    (touch.x, touch.y) = (x, y);
    // How broad and how firm it is, no window says: what the specifications
    // of touch and pointer events have for that.
    (touch.radius_x, touch.radius_y) = (1.0, 1.0);
    touch.pressure = 0.5;
    touch.type_ = match event {
        Touch::Down => cef::CEF_TET_PRESSED,
        Touch::Move => cef::CEF_TET_MOVED,
        Touch::Up => cef::CEF_TET_RELEASED,
        Touch::Cancel => cef::CEF_TET_CANCELLED,
    };
    touch.pointer_type = cef::CEF_POINTER_TYPE_TOUCH;
    touch
}

/// Whether the last finger just left the page after it pushed something.
fn let_go() -> bool {
    let mut fingers = FINGERS.lock().unwrap();
    fingers.down == 0 && std::mem::take(&mut fingers.pushed) && !popup::shows()
}

/// Ends what a finger pushed. The engine would let it run on, but in a frame
/// with a process of its own, as an activity's is, it neither moves it nor
/// ends the run, and takes the next tap for the one that stops it. So a finger
/// comes down beside the page, where nothing hears of it, and stops it there.
fn stop_run(host: *mut cef::cef_browser_host_t) {
    for event in [Touch::Down, Touch::Cancel] {
        // SAFETY: a live host on the UI thread; the event is lent.
        unsafe { call!(host.send_touch_event(&touch(0, -100.0, -100.0, event))) }
    }
}

fn button(button: wire::Button) -> cef::cef_mouse_button_type_t {
    match button {
        wire::Button::Left => cef::MBT_LEFT,
        wire::Button::Middle => cef::MBT_MIDDLE,
        wire::Button::Right => cef::MBT_RIGHT,
    }
}

const NO_RANGE: cef::cef_range_t = cef::cef_range_t {
    from: u32::MAX,
    to: u32::MAX,
};

pub(crate) fn handle(message: ToHelper) {
    if let ToHelper::Start { .. } = message {
        // Read before the engine started (`browser_process`).
        return;
    }
    if let ToHelper::Open(open) = message {
        create(open);
        return;
    }
    if let ToHelper::Close = message {
        close();
        return;
    }
    if let ToHelper::Push { body } = &message {
        crate::push(body);
        return;
    }
    if let ToHelper::Resize {
        width,
        height,
        scale,
    } = message
    {
        let changed = {
            let mut view = state().view.lock().unwrap();
            let changed = view.scale != scale;
            *view = crate::View {
                width: width.max(1),
                height: height.max(1),
                scale: if scale > 0.0 { scale } else { 1.0 },
            };
            changed
        };
        watchdog::watch();
        if let Some(host) = browser_host() {
            let host = host.ptr();
            // SAFETY: a live host on the UI thread.
            unsafe {
                if changed {
                    call!(host.notify_screen_info_changed());
                }
                call!(host.was_resized());
            }
        }
        return;
    }
    let Some(host) = browser_host() else {
        return;
    };
    let host = host.ptr();
    // SAFETY: a live host on the UI thread; every struct passed is lent.
    unsafe {
        match message {
            ToHelper::Pointer {
                x,
                y,
                event,
                modifiers,
            } => {
                let at = mouse(x, y, modifiers);
                match event {
                    Pointer::Move => call!(host.send_mouse_move_event(&at, 0)),
                    Pointer::Leave => call!(host.send_mouse_move_event(&at, 1)),
                    Pointer::Down(b, clicks) => {
                        call!(host.send_mouse_click_event(&at, button(b), 0, clicks as c_int))
                    }
                    Pointer::Up(b, clicks) => {
                        call!(host.send_mouse_click_event(&at, button(b), 1, clicks as c_int))
                    }
                }
            }
            ToHelper::Wheel {
                x,
                y,
                dx,
                dy,
                modifiers,
            } => {
                let at = mouse(x, y, modifiers);
                call!(host.send_mouse_wheel_event(&at, dx, dy));
            }
            ToHelper::Finger {
                number,
                x,
                y,
                event,
            } => {
                if let Some(touch) = finger(number, x, y, event) {
                    call!(host.send_touch_event(&touch));
                    if let_go() {
                        stop_run(host)
                    }
                }
            }
            #[cfg(target_os = "macos")]
            ToHelper::Key(key) => macos::press(host, &key),
            #[cfg(not(target_os = "macos"))]
            ToHelper::Key(key) => {
                let mut event: cef::cef_key_event_t = zeroed();
                event.size = std::mem::size_of::<cef::cef_key_event_t>();
                event.type_ = match key.kind {
                    KeyKind::Down => cef::KEYEVENT_RAWKEYDOWN,
                    KeyKind::Up => cef::KEYEVENT_KEYUP,
                    KeyKind::Char => cef::KEYEVENT_CHAR,
                };
                event.modifiers = key.modifiers;
                event.windows_key_code = key.code;
                event.native_key_code = key.native;
                event.character = key.character;
                event.unmodified_character = key.unmodified;
                call!(host.send_key_event(&event));
            }
            ToHelper::Compose { text, cursor } => {
                let units = text.encode_utf16().count() as u32;
                let text = Text::new(&text);
                let underline = cef::cef_composition_underline_t {
                    size: std::mem::size_of::<cef::cef_composition_underline_t>(),
                    range: cef::cef_range_t { from: 0, to: units },
                    color: 0xff00_0000,
                    background_color: 0,
                    thick: 0,
                    style: cef::CEF_CUS_SOLID,
                };
                let selection = cef::cef_range_t {
                    from: cursor.min(units),
                    to: cursor.min(units),
                };
                call!(host.ime_set_composition(&text.cef(), 1, &underline, &NO_RANGE, &selection));
            }
            ToHelper::Commit { text } => {
                let text = Text::new(&text);
                call!(host.ime_commit_text(&text.cef(), &NO_RANGE, 0));
            }
            ToHelper::Paste { text } => inject::paste(&text),
            ToHelper::CancelComposition => call!(host.ime_cancel_composition()),
            ToHelper::Focus(focus) => {
                call!(host.set_focus(focus as c_int));
                if focus && shows_player() {
                    crate::run_script(player::FOCUS);
                }
            }
            ToHelper::PointerLock(granted) => inject::grant(granted),
            ToHelper::Motion { dx, dy } => inject::motion(dx, dy),
            // The app resizes the view itself.
            ToHelper::LeaveFullscreen => call!(host.exit_fullscreen(0)),
            // Out of sight it paints nothing, its sound goes on, and the
            // engine lets the display go dark over its video.
            ToHelper::Seen(seen) => call!(host.was_hidden(c_int::from(!seen))),
            _ => {}
        }
    }
}
