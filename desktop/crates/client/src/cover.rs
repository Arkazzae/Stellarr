//! Whether other windows lie over all of one, which Windows does not say. It
//! is worked out as Chrome does (native_window_occlusion_tracker_win.cc).
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, RECT},
    Graphics::Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
    UI::WindowsAndMessaging::{
        EnumWindows, GWL_EXSTYLE, GetWindowLongW, IsIconic, IsWindowVisible, WS_EX_LAYERED,
        WS_EX_TRANSPARENT,
    },
};

/// Whether nothing of the window `hwnd` can be seen: others cover it, or it
/// is on another virtual desktop.
pub fn covered(hwnd: isize) -> bool {
    struct Look {
        window: HWND,
        /// What of it no window looked at so far covers.
        rest: Vec<RECT>,
    }
    unsafe extern "system" fn next(hwnd: HWND, look: LPARAM) -> i32 {
        // SAFETY: EnumWindows calls back on this thread before it returns, and
        // nothing else holds the look meanwhile.
        let look = unsafe { &mut *(look as *mut Look) };
        // The windows come from the top down, so those over it come first.
        if hwnd == look.window {
            return 0;
        }
        if let Some(over) = opaque(hwnd) {
            look.rest = look.rest.iter().flat_map(|r| without(r, &over)).collect();
        }
        i32::from(!look.rest.is_empty())
    }
    let window = hwnd as HWND;
    let Some(all) = bounds(window) else {
        return false;
    };
    if cloaked(window) {
        return true;
    }
    let mut look = Look {
        window,
        rest: vec![all],
    };
    // SAFETY: the look outlives the call and its pointer fits.
    unsafe { EnumWindows(Some(next), std::ptr::from_mut(&mut look) as LPARAM) };
    look.rest.is_empty()
}

/// Where a window that hides what is under it lies.
fn opaque(hwnd: HWND) -> Option<RECT> {
    // SAFETY: these take any window's handle, also of one that went.
    let (shown, style) = unsafe {
        let shown = IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0;
        (shown, GetWindowLongW(hwnd, GWL_EXSTYLE) as u32)
    };
    let clear = style & (WS_EX_LAYERED | WS_EX_TRANSPARENT) != 0;
    (shown && !clear && !cloaked(hwnd))
        .then(|| bounds(hwnd))
        .flatten()
}

/// An attribute of the window as the desktop's compositor has it.
fn attribute<T: Copy>(hwnd: HWND, which: i32, mut value: T) -> Option<T> {
    // SAFETY: the value has the size said and lives through the call.
    let done = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            which as u32,
            std::ptr::from_mut(&mut value).cast(),
            size_of::<T>() as u32,
        )
    };
    (done >= 0).then_some(value)
}
/// The window's frame, without the shadow around it.
fn bounds(hwnd: HWND) -> Option<RECT> {
    let none = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    attribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, none).filter(|r| !empty(r))
}
fn cloaked(hwnd: HWND) -> bool {
    attribute(hwnd, DWMWA_CLOAKED, 0u32).is_some_and(|by| by != 0)
}

fn empty(r: &RECT) -> bool {
    r.left >= r.right || r.top >= r.bottom
}
/// What of `r` is outside `over`, in up to four pieces.
fn without(r: &RECT, over: &RECT) -> Vec<RECT> {
    let shared = RECT {
        left: r.left.max(over.left),
        top: r.top.max(over.top),
        right: r.right.min(over.right),
        bottom: r.bottom.min(over.bottom),
    };
    if empty(&shared) {
        return vec![*r];
    }
    let piece = |left, top, right, bottom| RECT {
        left,
        top,
        right,
        bottom,
    };
    let mut rest = vec![
        piece(r.left, r.top, r.right, shared.top),
        piece(r.left, shared.bottom, r.right, r.bottom),
        piece(r.left, shared.top, shared.left, shared.bottom),
        piece(shared.right, shared.top, r.right, shared.bottom),
    ];
    rest.retain(|r| !empty(r));
    rest
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, MoveWindow, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
    };

    #[test]
    fn a_window_is_covered_once_nothing_of_it_is_left() {
        let rect = |left, top, right, bottom| RECT {
            left,
            top,
            right,
            bottom,
        };
        let covered = |over: &[RECT]| {
            let mut rest = vec![rect(0, 0, 100, 80)];
            for o in over {
                rest = rest.iter().flat_map(|r| without(r, o)).collect();
            }
            rest.is_empty()
        };
        assert!(!covered(&[]));
        assert!(covered(&[rect(-8, -8, 200, 80)]));
        assert!(!covered(&[rect(0, 0, 99, 80)]));
        assert!(!covered(&[rect(100, 0, 200, 80), rect(0, 80, 100, 90)]));
        // Several cover it together.
        let halves = [rect(0, 0, 60, 90), rect(50, 0, 100, 40)];
        assert!(!covered(&halves));
        assert!(covered(&[halves[0], halves[1], rect(55, 40, 100, 80)]));
        // One in its middle leaves all around it.
        let middle = without(&rect(0, 0, 100, 80), &rect(40, 30, 60, 50));
        assert_eq!(middle.len(), 4);
        let area = |r: &RECT| (r.right - r.left) * (r.bottom - r.top);
        assert_eq!(middle.iter().map(area).sum::<i32>(), 8000 - 400);
    }

    #[test]
    fn a_window_over_another_covers_it_until_it_moves_away() {
        let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
        let open = |x, y, side| {
            // SAFETY: a class of the system's own and a window of this thread.
            let hwnd = unsafe {
                CreateWindowExW(
                    WS_EX_TOPMOST,
                    class.as_ptr(),
                    std::ptr::null(),
                    WS_POPUP | WS_VISIBLE,
                    x,
                    y,
                    side,
                    side,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null(),
                )
            };
            assert!(!hwnd.is_null());
            hwnd
        };
        let under = open(40, 40, 120);
        assert!(!covered(under as isize));
        let over = open(30, 30, 140);
        assert!(covered(under as isize) && !covered(over as isize));
        // SAFETY: this thread's own windows.
        unsafe {
            MoveWindow(over, 60, 30, 140, 140, 0);
            assert!(!covered(under as isize));
            MoveWindow(over, 30, 30, 140, 140, 0);
            assert!(covered(under as isize));
            DestroyWindow(over);
            assert!(!covered(under as isize));
            DestroyWindow(under);
        }
    }
}
