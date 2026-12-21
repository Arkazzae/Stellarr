//! The system's pointer, kept for an activity page that holds it, as a
//! browser does for `requestPointerLock`: hidden, held in the window, and
//! its motion handed on while the pointer itself stays where it was.
use winit::window::{CursorGrabMode, Window};

/// Holds the pointer in the window: locked in place where the system can
/// (macOS, Wayland), kept inside the window elsewhere (X11, Windows), where
/// the motion still comes as it is. False when neither works.
pub fn hold(window: &Window) -> bool {
    let held = window
        .set_cursor_grab(CursorGrabMode::Locked)
        .or_else(|_| window.set_cursor_grab(CursorGrabMode::Confined))
        .is_ok();
    if held {
        window.set_cursor_visible(false);
    }
    held
}

pub fn free(window: &Window) {
    let _ = window.set_cursor_grab(CursorGrabMode::None);
    window.set_cursor_visible(true);
}

/// The pointer's motion in logical pixels. macOS and Wayland give it so;
/// X11 and Windows give the device's own counts, about a physical pixel
/// each.
pub fn motion((dx, dy): (f64, f64), scale: f64, logical: bool) -> (f32, f32) {
    let k = if logical || cfg!(target_os = "macos") {
        1.0
    } else {
        scale.max(0.5)
    };
    ((dx / k) as f32, (dy / k) as f32)
}

#[test]
fn motion_comes_in_logical_pixels() {
    let logical = cfg!(target_os = "macos");
    let expected = if logical { (4.0, -2.0) } else { (2.0, -1.0) };
    assert_eq!(motion((4.0, -2.0), 2.0, false), expected);
    assert_eq!(motion((4.0, -2.0), 2.0, true), (4.0, -2.0));
}
