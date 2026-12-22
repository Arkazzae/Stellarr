//! A power request, as Chrome makes (power_save_blocker_win.cc). It belongs
//! to the app, not to the thread that made it.
use super::What;
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE},
    System::{
        Power::{
            POWER_REQUEST_TYPE, PowerClearRequest, PowerCreateRequest, PowerRequestDisplayRequired,
            PowerRequestExecutionRequired, PowerRequestSystemRequired, PowerSetRequest,
        },
        Threading::{POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0},
    },
};

pub(super) struct Guard {
    request: HANDLE,
    kinds: &'static [POWER_REQUEST_TYPE],
}
impl Guard {
    pub fn hold(what: What) -> Option<Self> {
        let mut reason: Vec<u16> = what.reason().encode_utf16().chain([0]).collect();
        let context = REASON_CONTEXT {
            Version: 0,
            Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
            Reason: REASON_CONTEXT_0 {
                SimpleReasonString: reason.as_mut_ptr(),
            },
        };
        // SAFETY: the context and its text, ended by a zero, live through the
        // call, which copies them.
        let request = unsafe { PowerCreateRequest(&context) };
        if request.is_null() || request == INVALID_HANDLE_VALUE {
            return None;
        }
        // The display alone does not keep a computer older than Windows 11
        // from falling asleep under it.
        let kinds: &[POWER_REQUEST_TYPE] = match what {
            What::Computer => &[PowerRequestExecutionRequired],
            What::Display => &[PowerRequestDisplayRequired, PowerRequestSystemRequired],
        };
        for kind in kinds {
            // SAFETY: the request made above.
            unsafe { PowerSetRequest(request, *kind) };
        }
        Some(Self { request, kinds })
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        // SAFETY: the request is this guard's own and is closed once.
        unsafe {
            for kind in self.kinds {
                PowerClearRequest(self.request, *kind);
            }
            CloseHandle(self.request);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The kinds of request the system lists with `what`'s reason, as it
    /// tells an administrator only. None to anybody else.
    fn listed(what: What) -> Option<Vec<String>> {
        let out = std::process::Command::new("powercfg")
            .arg("/requests")
            .output()
            .unwrap();
        if !out.status.success() {
            assert!(std::env::var_os("CI").is_none(), "{out:?}");
            return None;
        }
        let said = String::from_utf8_lossy(&out.stdout);
        let mut kind = "";
        let mut kinds = vec![];
        for line in said.lines().map(str::trim) {
            match line.strip_suffix(':') {
                Some(name) => kind = name,
                None if line == what.reason() => kinds.push(kind.to_owned()),
                None => {}
            }
        }
        Some(kinds)
    }

    #[test]
    fn the_system_lists_the_requests_while_they_are_held() {
        for (what, kinds) in [
            (What::Computer, &["EXECUTION"][..]),
            (What::Display, &["DISPLAY", "SYSTEM"][..]),
        ] {
            // Made on a thread that ends, and held all the same.
            struct Moved(Guard);
            // SAFETY: a power request belongs to no thread.
            unsafe impl Send for Moved {}
            let made = std::thread::spawn(move || Moved(Guard::hold(what).unwrap()));
            let Moved(guard) = made.join().unwrap();
            let Some(held) = listed(what) else {
                return;
            };
            assert_eq!(held, kinds, "{what:?}");
            drop(guard);
            assert_eq!(listed(what), Some(vec![]), "{what:?}");
        }
    }
}
