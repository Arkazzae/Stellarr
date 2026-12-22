//! Where the main window opens: as it was left, on the screens there are by
//! now, and what is kept of it for the next start.
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};
use stellarr_client::{
    layout,
    window::{self, Place},
};
use winit::{
    dpi::{LogicalSize, PhysicalPosition},
    event_loop::ActiveEventLoop,
    monitor::MonitorHandle,
    window::{Window, WindowAttributes},
};

/// How long the window is left alone before its place is written down: it
/// comes in many steps while it is carried or sized, and a system tells of
/// a window's new size before it says that it fills the screen.
const REST: Duration = Duration::from_millis(500);
/// The smallest window the app lays out, and more than any screen has.
pub const SMALLEST: (u32, u32) = (320, 300);
const LARGEST: u32 = 1 << 14;
const FAR: i32 = 1 << 16;
/// What a frame takes of a screen's height, and a taskbar.
const TITLE: u32 = 32;
const BAR: u32 = 64;

/// A screen as the system lays it out, in device pixels.
#[derive(Clone, Copy, Debug)]
struct Screen {
    at: (i32, i32),
    size: (u32, u32),
    scale: f64,
}
impl Screen {
    fn new(m: &MonitorHandle) -> Self {
        Self {
            at: m.position().into(),
            size: m.size().into(),
            scale: m.scale_factor(),
        }
    }
    fn area(&self) -> f64 {
        f64::from(self.size.0) * f64::from(self.size.1)
    }
    /// The size a window with this much of the height left over may have.
    fn room(&self, over: u32) -> (u32, u32) {
        let scaled = |device: u32| (f64::from(device) / self.scale) as u32;
        (
            scaled(self.size.0),
            scaled(self.size.1).saturating_sub(over),
        )
    }
    /// The device pixels a window takes here, its title included.
    fn frame(&self, place: &Place) -> (i32, i32) {
        let device = |logical: u32| (f64::from(logical) * self.scale).round() as i32;
        (device(place.width), device(place.height + TITLE))
    }
    /// How much of a window of this size at `at` is on it, from none to all.
    fn holds(&self, (w, h): (i32, i32), at: (i32, i32)) -> f64 {
        let along = |from: i32, long: i32, start: i32, size: u32| {
            let end = (from + long).min(start + size as i32);
            f64::from((end - from.max(start)).max(0))
        };
        let across = along(at.0, w, self.at.0, self.size.0);
        across * along(at.1, h, self.at.1, self.size.1) / (f64::from(w) * f64::from(h))
    }
}

/// The window of `kept`, or of a first start, on `screens`: where it was if
/// that is still on them, else on the nearest it fits. The main screen, where
/// the system names one, is the first.
fn fit(kept: Option<Place>, screens: &[Screen], main: bool) -> Place {
    let mut place = kept.unwrap_or_default();
    place.width = place.width.clamp(SMALLEST.0, LARGEST);
    place.height = place.height.clamp(SMALLEST.1, LARGEST);
    place.at = place
        .at
        .map(|(x, y)| (x.clamp(-FAR, FAR), y.clamp(-FAR, FAR)));
    let by_area = |a: &&Screen, b: &&Screen| a.area().total_cmp(&b.area());
    let part = |s: &Screen| place.at.map_or(0., |at| s.holds(s.frame(&place), at));
    let most = screens.iter().max_by(|a, b| part(a).total_cmp(&part(b)));
    let on = match (most.filter(|s| part(s) > 0.), kept) {
        (Some(screen), _) => Some(screen),
        _ if main => screens.first(),
        // Nobody knows on which screen the system will open it.
        (None, Some(_)) => screens.iter().max_by(by_area),
        (None, None) => screens.iter().min_by(by_area),
    };
    let Some(on) = on else { return place };
    let frame = on.frame(&place);
    let held = |s: &Screen| place.at.map_or(0., |at| s.holds(frame, at));
    let shown: f64 = screens.iter().map(held).sum();
    let (w, h) = on.room(if kept.is_some() { TITLE } else { TITLE + BAR });
    let (width, height) = (place.width.min(w), place.height.min(h));
    let same = (width, height) == (place.width, place.height);
    place.width = width.max(SMALLEST.0);
    place.height = height.max(SMALLEST.1);
    // One that lies over two screens stays there.
    if same && shown > 0.95 {
        return place;
    }
    let (fw, fh) = on.frame(&place);
    let free = (on.size.0 as i32 - fw, on.size.1 as i32 - fh);
    let start = |free: i32, from: i32, was: Option<i32>, middle: i32| match was {
        Some(was) => was.clamp(from, from + free.max(0)),
        None => from + middle.max(0),
    };
    // A taskbar is most often at the foot.
    let bar = (f64::from(BAR) * on.scale) as i32;
    let was = place.at.filter(|_| shown > 0.);
    place.at = Some((
        start(free.0, on.at.0, was.map(|at| at.0), free.0 / 2),
        start(free.1, on.at.1, was.map(|at| at.1), (free.1 - bar) / 2),
    ));
    place
}

/// Follows the main window and keeps its place.
#[derive(Default)]
pub struct Keeper {
    /// None where nothing is kept: the scripted runs.
    file: Option<PathBuf>,
    place: Place,
    settles: Option<Instant>,
}
impl Keeper {
    /// The window as it was left, for a person's session.
    pub fn open(
        events: &ActiveEventLoop,
        attributes: WindowAttributes,
    ) -> (Self, WindowAttributes) {
        let file = window::location();
        let kept = file.as_deref().and_then(layout::read);
        let main = events.primary_monitor();
        let named = main.is_some();
        let screens: Vec<Screen> = main
            .into_iter()
            .chain(events.available_monitors())
            .map(|m| Screen::new(&m))
            .filter(|s| s.size.0 > 0 && s.size.1 > 0 && s.scale > 0.)
            .collect();
        let place = fit(kept, &distinct(screens), named);
        let mut attributes = attributes
            .with_inner_size(LogicalSize::new(place.width, place.height))
            .with_maximized(place.maximized);
        if let Some((x, y)) = place.at {
            attributes = attributes.with_position(PhysicalPosition::new(x, y));
        }
        let keeper = Self {
            file,
            place,
            settles: None,
        };
        (keeper, attributes)
    }
    /// How large everything in it is, in percent.
    pub fn zoom(&self) -> u32 {
        self.place.zoom
    }
    pub fn zoomed(&mut self, percent: u32) {
        self.place.zoom = percent;
        if let Some(file) = &self.file {
            let _ = layout::keep(file, self.place);
        }
    }
    /// The window moved or changed its size.
    pub fn moved(&mut self) {
        if self.file.is_some() {
            self.settles = Some(Instant::now() + REST)
        }
    }
    /// When the window will have rested.
    pub fn due(&self) -> Option<Instant> {
        self.settles
    }
    /// Keeps the window's place once it rests, or now as the app closes.
    /// One that is full screen or minimized has the place it goes back to.
    pub fn settle(&mut self, window: &Window, closing: bool) {
        let rested = |at: Instant| closing || at <= Instant::now();
        let (Some(file), true) = (&self.file, self.settles.is_some_and(rested)) else {
            return;
        };
        self.settles = None;
        let size = window.inner_size();
        if window.fullscreen().is_some() || window.is_minimized() == Some(true) || size.width == 0 {
            return;
        }
        let mut place = self.place;
        place.maximized = window.is_maximized();
        if place.maximized {
            // On another screen than it was: that is where it opens.
            if let Some(screen) = window.current_monitor().map(|m| Screen::new(&m))
                && let Some(at) = place.at
                && screen.holds(screen.frame(&place), at) == 0.
            {
                place.at = Some(screen.at)
            }
        } else {
            let inside: LogicalSize<u32> = size.to_logical(window.scale_factor());
            (place.width, place.height) = (inside.width, inside.height);
            place.at = window.outer_position().ok().map(Into::into);
        }
        if place != self.place {
            self.place = place;
            let _ = layout::keep(file, place);
        }
    }
}

/// The main screen is among all of them once more.
fn distinct(screens: Vec<Screen>) -> Vec<Screen> {
    let mut out: Vec<Screen> = Vec::with_capacity(screens.len());
    for screen in screens {
        if out.iter().all(|s| s.at != screen.at) {
            out.push(screen)
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAPTOP: Screen = Screen {
        at: (0, 0),
        size: (1366, 768),
        scale: 1.,
    };
    /// Left of the laptop, at 150 %.
    const LARGE: Screen = Screen {
        at: (-3840, -400),
        size: (3840, 2160),
        scale: 1.5,
    };
    fn kept(width: u32, height: u32, at: (i32, i32)) -> Option<Place> {
        Some(Place {
            width,
            height,
            at: Some(at),
            ..Place::default()
        })
    }

    #[test]
    fn a_first_start_fits_the_screen_and_stands_in_its_middle() {
        let place = fit(None, &[LAPTOP], true);
        assert_eq!((place.width, place.height), (1280, 672));
        assert_eq!(place.at, Some((43, 0)));
        let place = fit(None, &[LARGE, LAPTOP], true);
        assert_eq!((place.width, place.height), (1280, 800));
        assert_eq!(place.at, Some((-2880, 8)));
        // Where no screen is the main one, it is to fit any of them.
        assert_eq!(fit(None, &[LARGE, LAPTOP], false).height, 672);
        assert_eq!(fit(None, &[], false), Place::default());
        let small = Screen {
            size: (300, 200),
            ..LAPTOP
        };
        let place = fit(None, &[small], true);
        assert_eq!((place.width, place.height), SMALLEST);
        assert_eq!(place.at, Some((0, 0)));
    }

    #[test]
    fn a_window_comes_back_where_it_was_and_never_off_the_screens() {
        let both = [LAPTOP, LARGE];
        // On either screen, and over the two of them.
        for place in [
            kept(900, 600, (100, 60)),
            kept(1500, 1200, (-3000, -300)),
            kept(1000, 600, (-500, 20)),
        ] {
            assert_eq!(fit(place, &both, true), place.unwrap());
        }
        // Its screen is gone, or it hangs far over the edge of one.
        for (place, at) in [
            (kept(900, 600, (-3000, -300)), (233, 36)),
            (kept(900, 600, (1300, 700)), (466, 136)),
            (kept(900, 600, (-700, -90)), (0, 0)),
        ] {
            let place = fit(place, &[LAPTOP], true);
            assert_eq!((place.width, place.height), (900, 600));
            assert_eq!(place.at, Some(at));
        }
        // The screen is smaller than it was, or the file says nonsense.
        let place = fit(kept(1900, 1000, (10, 10)), &[LAPTOP], true);
        assert_eq!((place.width, place.height), (1366, 736));
        assert_eq!(place.at, Some((0, 0)));
        let place = fit(kept(0, u32::MAX, (i32::MIN, i32::MAX)), &[LAPTOP], true);
        assert_eq!((place.width, place.height), (320, 736));
        // Wayland names neither a place nor a main screen.
        let nowhere = Place {
            at: None,
            ..kept(1900, 1000, (0, 0)).unwrap()
        };
        let place = fit(Some(nowhere), &both, false);
        assert_eq!((place.width, place.height), (1900, 1000));
    }
}
