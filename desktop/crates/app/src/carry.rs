//! A window without a frame that goes along with a finger, or an edge of it
//! that does. A system carries such a window for a mouse alone, and macOS has
//! nothing that sizes it, so there a mouse has its edges from here too.
use stellarr_demo::{Edge, PIP_LEAST};
use winit::{
    dpi::{LogicalSize, PhysicalPosition, PhysicalSize},
    event::WindowEvent,
    window::Window,
};

/// How long to wait for word of the last step, in milliseconds. A window
/// manager may leave the window as it is and say nothing.
const WAIT: u64 = 100;

/// A window on the screen, in device pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Frame {
    at: (i32, i32),
    size: (i32, i32),
}
impl Frame {
    /// The window once what holds it went `by` from where it took it: the
    /// whole of it goes along, or one edge, and the opposite one stays.
    fn carried(self, edge: Option<Edge>, by: (f64, f64), least: (i32, i32)) -> Self {
        use Edge::*;
        let by = (by.0.round() as i32, by.1.round() as i32);
        let Some(edge) = edge else {
            let at = (self.at.0 + by.0, self.at.1 + by.1);
            return Self { at, ..self };
        };
        // The start of a side moves with its near edge, its end with the far.
        let side = |at: i32, long: i32, by: i32, least: i32, near: bool, far: bool| {
            let to = match (near, far) {
                (true, _) => long - by,
                (_, true) => long + by,
                _ => long,
            };
            let to = to.max(least.min(long));
            (if near { at + long - to } else { at }, to)
        };
        let west = matches!(edge, West | NorthWest | SouthWest);
        let east = matches!(edge, East | NorthEast | SouthEast);
        let north = matches!(edge, North | NorthWest | NorthEast);
        let south = matches!(edge, South | SouthWest | SouthEast);
        let (x, width) = side(self.at.0, self.size.0, by.0, least.0, west, east);
        let (y, height) = side(self.at.1, self.size.1, by.1, least.1, north, south);
        Self {
            at: (x, y),
            size: (width, height),
        }
    }
}

/// What holds a window, and since when.
pub struct Carry {
    /// None holds all of it.
    edge: Option<Edge>,
    /// Where on the screen it was taken, and the window then.
    from: (f64, f64),
    was: Frame,
    /// When it was last asked to move and to change its size, until it is
    /// said to have done so. Where a finger is in a window says nothing of
    /// the screen in between.
    asked: [Option<u64>; 2],
}

impl Carry {
    /// Takes `window` at `at`, a place in it in device pixels. None where the
    /// system does not let a window place itself, as on Wayland, and this one
    /// would have to.
    pub fn new(window: &Window, edge: Option<Edge>, at: PhysicalPosition<f64>) -> Option<Self> {
        let place = window.outer_position();
        let stays = matches!(edge, Some(Edge::East | Edge::South | Edge::SouthEast));
        if place.is_err() && !stays {
            return None;
        }
        Some(Self {
            edge,
            from: on_screen(window, at),
            was: Frame {
                at: place.map_or((0, 0), Into::into),
                size: window.inner_size().into(),
            },
            asked: [None; 2],
        })
    }
    /// Goes on to `at`. True when the window has its new size already, which
    /// nothing more will tell of.
    pub fn to(&mut self, window: &Window, at: PhysicalPosition<f64>, now: u64) -> bool {
        let waits = |then: Option<u64>| then.is_some_and(|then| now < then + WAIT);
        if self.asked.into_iter().any(waits) {
            return false;
        }
        self.asked = [None; 2];
        let (x, y) = on_screen(window, at);
        let by = (x - self.from.0, y - self.from.1);
        let least = LogicalSize::<u32>::from(PIP_LEAST);
        let least = least.to_physical::<i32>(window.scale_factor());
        let to = self.was.carried(self.edge, by, least.into());
        let size: (i32, i32) = window.inner_size().into();
        let mut sized = false;
        // First its size: macOS may keep its foot in place and not its top.
        if self.edge.is_some() && to.size != size {
            let (w, h) = to.size;
            sized = window.request_inner_size(PhysicalSize::new(w, h)).is_some();
            self.asked[1] = (!sized).then_some(now);
        }
        let (x, y) = to.at;
        if (window.outer_position()).is_ok_and(|p| p != PhysicalPosition::new(x, y)) {
            window.set_outer_position(PhysicalPosition::new(x, y));
            self.asked[0] = Some(now);
        }
        sized
    }
    /// The window tells what became of it.
    pub fn hear(&mut self, event: &WindowEvent) {
        match event {
            WindowEvent::Moved(_) => self.asked[0] = None,
            WindowEvent::Resized(_) => self.asked[1] = None,
            _ => {}
        }
    }
}

/// A place in a window on the screen, or in the window alone where the system
/// does not tell where that is.
fn on_screen(window: &Window, at: PhysicalPosition<f64>) -> (f64, f64) {
    let (x, y): (i32, i32) = window.inner_position().map_or((0, 0), Into::into);
    (f64::from(x) + at.x, f64::from(y) + at.y)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WAS: Frame = Frame {
        at: (100, 200),
        size: (400, 225),
    };
    fn to(edge: Edge, by: (f64, f64)) -> ((i32, i32), (i32, i32)) {
        let to = WAS.carried(Some(edge), by, (160, 90));
        (to.at, to.size)
    }

    #[test]
    fn all_of_a_window_goes_along_and_keeps_its_size() {
        let to = WAS.carried(None, (-130.4, 20.6), (160, 90));
        assert_eq!((to.at, to.size), ((-30, 221), WAS.size));
    }

    #[test]
    fn an_edge_goes_along_and_the_opposite_one_stays() {
        assert_eq!(to(Edge::East, (30., 50.)), ((100, 200), (430, 225)));
        assert_eq!(to(Edge::South, (30., 50.)), ((100, 200), (400, 275)));
        assert_eq!(to(Edge::West, (30., 50.)), ((130, 200), (370, 225)));
        assert_eq!(to(Edge::North, (30., -50.)), ((100, 150), (400, 275)));
        assert_eq!(to(Edge::NorthEast, (30., 50.)), ((100, 250), (430, 175)));
        assert_eq!(to(Edge::SouthWest, (30., 50.)), ((130, 200), (370, 275)));
    }

    #[test]
    fn a_window_gets_no_smaller_than_it_may_and_stands_still_then() {
        assert_eq!(to(Edge::SouthEast, (-900., -900.)), ((100, 200), (160, 90)));
        assert_eq!(to(Edge::NorthWest, (900., 900.)), ((340, 335), (160, 90)));
        // One that is smaller already does not jump.
        let small = Frame {
            size: (120, 60),
            ..WAS
        };
        let to = small.carried(Some(Edge::West), (10., 0.), (160, 90));
        assert_eq!((to.at, to.size), ((100, 200), (120, 60)));
    }
}
