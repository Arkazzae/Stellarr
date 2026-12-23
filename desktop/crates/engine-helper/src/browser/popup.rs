//! Lists a page opens over itself, such as a `<select>`'s: a windowless
//! view gets them as a picture of their own, which goes over the view's
//! before the app sees it. Only while one shows is the view's picture kept
//! and copied; the rest of the time pictures go straight through.
//!
//! The engine places a list where a window would put it, which may run
//! past the view; it is moved inside, and presses over it are moved back
//! by as much, so they land on the row under the pointer.
//!
//! The app hears where the list is: what it draws over the page's picture
//! goes under it.

use crate::{cef, tell};
use std::sync::{LazyLock, Mutex, MutexGuard};
use stellarr_engine::FromHelper;
use stellarr_engine::wire::Rect;

/// A box in view pixels, which may lie partly outside the view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Place {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

impl Place {
    fn contains(self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.width && y < self.y + self.height
    }
}

/// A BGRA picture.
#[derive(Default)]
struct Picture {
    pixels: Vec<u8>,
    width: u32,
    height: u32,
}

impl Picture {
    /// Copies `width × height` pixels at `stride` bytes a row.
    ///
    /// # Safety
    /// `source` must be valid for reads of `stride * height` bytes.
    unsafe fn take(&mut self, source: *const u8, stride: usize, width: u32, height: u32) {
        let row = width as usize * 4;
        self.pixels.clear();
        self.pixels.reserve(row * height as usize);
        for y in 0..height as usize {
            // SAFETY: forwarded from the caller; `row <= stride`.
            let line = unsafe { std::slice::from_raw_parts(source.add(y * stride), row) };
            self.pixels.extend_from_slice(line);
        }
        self.width = width;
        self.height = height;
    }
}

#[derive(Default)]
struct Popup {
    shown: bool,
    /// Where the engine puts it, in CSS pixels.
    asked: Place,
    /// Where the app was told it is.
    told: Rect,
    list: Picture,
    view: Picture,
    composed: Vec<u8>,
}

static POPUP: LazyLock<Mutex<Popup>> = LazyLock::new(Default::default);

fn popup() -> MutexGuard<'static, Popup> {
    POPUP.lock().unwrap_or_else(|e| e.into_inner())
}

/// Where a list asked at `asked` (CSS pixels) is drawn in a view of
/// `width × height` pixels at `scale`: moved inside, as a window would be.
fn placed(asked: Place, scale: f32, (width, height): (u32, u32)) -> Place {
    let px = |v: i32| (v as f32 * scale).round() as i32;
    let mut p = Place {
        x: px(asked.x),
        y: px(asked.y),
        width: px(asked.width),
        height: px(asked.height),
    };
    p.x = p.x.min(width as i32 - p.width).max(0);
    p.y = p.y.min(height as i32 - p.height).max(0);
    p
}

impl Popup {
    fn placed(&self, scale: f32) -> Place {
        placed(self.asked, scale, (self.view.width, self.view.height))
    }

    /// The view with the list over it, and the part of it that holds the
    /// list.
    fn compose(&mut self, scale: f32) -> Rect {
        let Popup {
            list,
            view,
            composed,
            ..
        } = self;
        composed.clear();
        composed.extend_from_slice(&view.pixels);
        let at = placed(self.asked, scale, (view.width, view.height));
        let width = (list.width as i32).min(view.width as i32 - at.x).max(0) as usize;
        let height = (list.height as i32).min(view.height as i32 - at.y).max(0) as usize;
        let stride = view.width as usize * 4;
        for y in 0..height {
            let from = y * list.width as usize * 4;
            let to = (at.y as usize + y) * stride + at.x as usize * 4;
            composed[to..to + width * 4].copy_from_slice(&list.pixels[from..from + width * 4]);
        }
        Rect::new(at.x as u32, at.y as u32, width as u32, height as u32)
    }
}

/// The engine shows or hides a list. The view is painted again after
/// either: to have a picture under a new list, or to take an old one away.
pub(super) fn show(shown: bool) {
    let mut popup = popup();
    if !popup.told.is_empty() {
        tell(FromHelper::List(Rect::default()))
    }
    *popup = Popup::default();
    popup.shown = shown;
}

/// Whether a list shows.
pub(super) fn shows() -> bool {
    popup().shown
}

/// Where the engine puts the list, in CSS pixels.
pub(super) fn size(rect: &cef::cef_rect_t) {
    popup().asked = Place {
        x: rect.x,
        y: rect.y,
        width: rect.width.max(0),
        height: rect.height.max(0),
    };
}

/// A picture of the view or of the list. While a list shows, `send` gets
/// the view with the list over it, to send in place of the view's own, and
/// the part that changed. None when no list shows, or when there is no
/// picture of the view yet to put a list on.
///
/// # Safety
/// `source` must be valid for reads of `width * 4 * height` bytes.
pub(super) unsafe fn paint<R>(
    list: bool,
    source: *const u8,
    (width, height): (u32, u32),
    dirty: Rect,
    scale: f32,
    send: impl FnOnce(&[u8], u32, u32, Rect) -> R,
) -> Option<R> {
    let mut popup = popup();
    if !popup.shown {
        return None;
    }
    let stride = width as usize * 4;
    // SAFETY: forwarded from the caller.
    unsafe {
        if list {
            popup.list.take(source, stride, width, height)
        } else {
            popup.view.take(source, stride, width, height)
        }
    }
    // Nothing to put the list on yet: the view paints again on show.
    if popup.view.width == 0 {
        return None;
    }
    let at = popup.compose(scale);
    if popup.told != at {
        popup.told = at;
        tell(FromHelper::List(at))
    }
    let dirty = if list { at } else { dirty.union(at) };
    let (w, h) = (popup.view.width, popup.view.height);
    Some(send(&popup.composed, w, h, dirty))
}

/// How far a press at a point of the view, in view pixels, has to move to
/// land where the engine put the list, when it is over the list.
pub(super) fn aim(x: i32, y: i32, scale: f32) -> (i32, i32) {
    let popup = popup();
    if !popup.shown || popup.view.width == 0 {
        return (0, 0);
    }
    let at = popup.placed(scale);
    if !at.contains(x, y) {
        return (0, 0);
    }
    let px = |v: i32| (v as f32 * scale).round() as i32;
    (px(popup.asked.x) - at.x, px(popup.asked.y) - at.y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_past_the_view_is_moved_inside() {
        let asked = Place {
            x: 700,
            y: 500,
            width: 200,
            height: 150,
        };
        let at = placed(asked, 1.0, (800, 600));
        assert_eq!((at.x, at.y), (600, 450));
        let at = placed(asked, 2.0, (1600, 1200));
        assert_eq!((at.x, at.y, at.width), (1200, 900, 400));
        // Larger than the view: from its corner.
        let big = Place {
            x: 10,
            y: 10,
            width: 900,
            height: 50,
        };
        assert_eq!(placed(big, 1.0, (800, 600)).x, 0);
    }

    #[test]
    fn the_list_goes_over_the_view() {
        let mut popup = Popup {
            shown: true,
            asked: Place {
                x: 3,
                y: 1,
                width: 2,
                height: 2,
            },
            ..Default::default()
        };
        let view = [0u8; 4 * 4 * 4];
        let list = [9u8; 2 * 2 * 4];
        // SAFETY: both hold their pictures whole.
        unsafe {
            popup.view.take(view.as_ptr(), 16, 4, 4);
            popup.list.take(list.as_ptr(), 8, 2, 2);
        }
        // Asked at x 3, it is moved left by one to fit.
        assert_eq!(popup.compose(1.0), Rect::new(2, 1, 2, 2));
        let at = |x: usize, y: usize| popup.composed[(y * 4 + x) * 4];
        assert_eq!((at(1, 1), at(2, 1), at(3, 2), at(2, 3)), (0, 9, 9, 0));
    }
}
