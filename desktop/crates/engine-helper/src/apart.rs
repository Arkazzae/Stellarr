//! An activity with an origin of its own (`STELLARR_ACTIVITY_DOMAIN`): its
//! frame reads it by a cookie, stays at that origin and starts no service
//! worker. The app trades the launch's ticket, which works once, for the
//! cookie, so that a page that loads again needs no new launch.

use crate::cef::{self, Object, Ref, Text, call, zeroed};
use crate::{host, player, tell};
use std::sync::Mutex;
use stellarr_engine::FromHelper;
use stellarr_engine::wire::{Open, Pass};

/// What goes on once the engine has the cookie, or does not.
type Then = Box<dyn FnOnce(bool) + Send>;

unsafe extern "C" fn cookie_set(this: *mut cef::cef_set_cookie_callback_t, set: std::ffi::c_int) {
    // SAFETY: CEF calls back an object made in `admit`.
    let then = unsafe { Object::<cef::cef_set_cookie_callback_t, Mutex<Option<Then>>>::data(this) }
        .lock()
        .unwrap()
        .take();
    if let Some(then) = then {
        then(set != 0)
    }
}

/// Puts the activity's cookie into a context as the server would set it, but
/// for its partition: the profile has this one page. `then` runs on the UI
/// thread.
///
/// # Safety
/// `context` is a live context, on the UI thread.
pub(crate) unsafe fn admit(
    context: *mut cef::cef_request_context_t,
    src: &str,
    pass: &Pass,
    then: Then,
) {
    let (url, name, value, path) = (
        Text::new(src),
        Text::new(&pass.name),
        Text::new(&pass.value),
        Text::new("/"),
    );
    let mut cookie: cef::cef_cookie_t = zeroed();
    cookie.size = std::mem::size_of::<cef::cef_cookie_t>();
    cookie.name = name.cef();
    cookie.value = value.cef();
    cookie.path = path.cef();
    cookie.secure = 1;
    cookie.httponly = 1;
    cookie.same_site = cef::CEF_COOKIE_SAME_SITE_NO_RESTRICTION;
    let mut callback: cef::cef_set_cookie_callback_t = zeroed();
    callback.on_complete = Some(cookie_set);
    let callback = Object::create(callback, Mutex::new(Some(then)));
    // SAFETY: by the caller's promise; the manager's reference is ours, the
    // cookie is lent and the callback's reference goes to CEF.
    let asked = unsafe {
        Ref::adopt(call!(context.get_cookie_manager(std::ptr::null_mut()))).is_some_and(|manager| {
            let manager = manager.ptr();
            call!(manager.set_cookie(&url.cef(), &cookie, callback.clone().into_raw())) != 0
        })
    };
    if !asked {
        // SAFETY: the object made above, which CEF will not call back.
        unsafe { cookie_set(callback.ptr(), 0) }
    }
}

/// Whether the activity's own frame may be at `url`, by whichever way it goes
/// there: a script, a link, a form or the server's redirect. One on the
/// instance's address is held by the instance's headers.
pub(crate) fn stays(open: &Open, url: &str) -> bool {
    open.pass.is_none()
        || player::origin(&open.src).is_some_and(|own| player::origin(url) == Some(own))
}

unsafe extern "C" fn no_service_worker(
    _this: *mut cef::cef_scheme_handler_factory_t,
    browser: *mut cef::cef_browser_t,
    frame: *mut cef::cef_frame_t,
    _scheme: *const cef::cef_string_t,
    request: *mut cef::cef_request_t,
) -> *mut cef::cef_resource_handler_t {
    // SAFETY: references ours.
    unsafe {
        let _browser = Ref::adopt(browser);
        let _frame = Ref::adopt(frame);
        let Some(request) = Ref::adopt(request) else {
            return std::ptr::null_mut();
        };
        let request = request.ptr();
        if call!(request.get_resource_type()) != cef::RT_SERVICE_WORKER {
            return std::ptr::null_mut();
        }
        tell(FromHelper::Refused {
            what: "service worker".into(),
            url: cef::take(call!(request.get_url())),
        });
        host::resource_handler().into_raw()
    }
}

/// Keeps the activity from starting a service worker, whose answers would
/// stand in for the server's, headers and all. The browser fetches its script
/// itself, for no page and no process, and so asks none of the handlers that
/// see every other request; what it does ask is who answers for the host. The
/// helper does, with a 404. A page on the instance's address could have none
/// anyway. Returns whether the engine took the rule.
///
/// # Safety
/// `context` is a live context, on the UI thread.
pub(crate) unsafe fn without_service_workers(
    context: *mut cef::cef_request_context_t,
    src: &str,
) -> bool {
    let named = player::origin(src).and_then(|own| own.strip_prefix("https://"));
    let Some(host) = named.and_then(|own| own.split(':').next()) else {
        return false;
    };
    let (scheme, host) = (Text::new("https"), Text::new(host));
    let mut factory: cef::cef_scheme_handler_factory_t = zeroed();
    factory.create = Some(no_service_worker);
    let factory = Object::create(factory, ());
    // SAFETY: by the caller's promise; the strings are lent, the factory's
    // reference goes to CEF.
    unsafe {
        call!(context.register_scheme_handler_factory(
            &scheme.cef(),
            &host.cef(),
            factory.into_raw(),
        )) != 0
    }
}

/// Lets the host page frame an activity whose server is in the person's
/// network or on this computer. The page is the helper's, so the engine does
/// not see that the instance is there too, and would hold the frame back.
///
/// The setting is the host page's alone and names no address. What holds it to
/// the activity's origin and port is that page's policy (`frame-src`) and
/// [`stays`]. The activity asks as itself, so it gets nothing by this.
///
/// # Safety
/// `context` is a live context, on the UI thread.
pub(crate) unsafe fn frames_near(context: *mut cef::cef_request_context_t, origin: &str) {
    let page = Text::new(origin);
    for near in [
        cef::CEF_CONTENT_SETTING_TYPE_LOCAL_NETWORK,
        cef::CEF_CONTENT_SETTING_TYPE_LOOPBACK_NETWORK,
    ] {
        let allow = cef::CEF_CONTENT_SETTING_VALUE_ALLOW;
        // SAFETY: by the caller's promise; the strings are lent.
        unsafe { call!(context.set_content_setting(&page.cef(), &page.cef(), near, allow)) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn own() -> Open {
        Open {
            origin: "https://chat.test".into(),
            src: "https://a1.act.chat.test:8443/index.html".into(),
            pass: Some(Box::new(Pass {
                name: "n".into(),
                value: "v".into(),
            })),
            ..Default::default()
        }
    }

    #[test]
    fn an_activity_with_an_origin_of_its_own_stays_there() {
        let mut open = own();
        for url in [
            "https://a1.act.chat.test:8443/index.html",
            "https://a1.act.chat.test:8443/level/2?x#y",
        ] {
            assert!(stays(&open, url), "{url}");
        }
        for url in [
            "https://a1.act.chat.test/index.html",
            "https://a2.act.chat.test:8443/index.html",
            "https://chat.test/_stellarr/host/index.html",
            "https://a1.act.chat.test:8443.example.org/",
            "https://x@a1.act.chat.test:8443/",
            "http://a1.act.chat.test:8443/index.html",
            "https://example.org/",
            "about:blank",
            "data:text/html,x",
            "blob:https://a1.act.chat.test:8443/1",
        ] {
            assert!(!stays(&open, url), "{url}");
        }
        open.pass = None;
        assert!(stays(&open, "https://example.org/"));
    }
}
