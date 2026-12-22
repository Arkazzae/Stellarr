//! What a pane lays out and paints itself, where the shared blocks have no
//! shape for it.
use super::frame::Frame;
use super::*;
use crate::chat_ops::card::Entry;
use crate::controls::State;

/// A row of a card, or a strip between two of them.
pub(super) trait Piece {
    /// Adds itself to `f` from the top left of `at`, as wide as `at`, and
    /// says how high it came out.
    fn place(self: Box<Self>, f: &mut Frame, at: Rect) -> u32;
    /// Whether it counts as a row of its card, with a rule between it and
    /// the row before it.
    fn ruled(&self) -> bool {
        true
    }
    /// Whether the rule over it is a pixel of its own, as in a row that is
    /// as tall as what is in it.
    fn under_rule(&self) -> bool {
        false
    }
    /// Whether the rows after it begin anew, without a rule over the first.
    fn begins(&self) -> bool {
        false
    }
    /// What it says, for the tests.
    #[cfg(test)]
    fn words(&self) -> String {
        String::new()
    }
}
/// What a piece paints itself, laid out already.
pub(super) trait Drawn {
    /// It is `hot` while the pointer is on `r` and nothing covers it there,
    /// and draws its own ring while it has the keyboard.
    fn draw(&self, c: &ChatScene, s: &mut Surface, r: Rect, at: State);
    /// How far over and under `r` it may paint, as when it is carried.
    fn strays(&self) -> i32 {
        0
    }
    /// What is typed in it at `r` and the box of its words, for a field.
    fn entry(&self, _: &ChatScene, _: Rect) -> Option<(Rect, Entry<Hit>)> {
        None
    }
    /// How a reader meets it. One that cannot be pressed is read by its name
    /// and its detail, where the pane has it.
    fn said(&self) -> Said {
        Said::default()
    }
}
/// Boxes in lines `room` wide from `left` and `top`, as in a flex row that
/// wraps: the first line begins `indent` further in, `across` is between two
/// boxes and `down` between two lines, and each stands in the middle of its
/// line. Says where they are and how tall they came out.
pub(super) fn flow(
    sizes: impl IntoIterator<Item = (u32, u32)>,
    (left, top, room): (i32, i32, u32),
    indent: u32,
    (across, down): (u32, u32),
) -> (Vec<Rect>, u32) {
    let mut out: Vec<Rect> = vec![];
    let (mut x, mut y, mut high, mut first) = (indent, 0, 0, 0);
    let centre = |line: &mut [Rect], high: u32| {
        for r in line {
            r.y += (high - r.height) as i32 / 2;
        }
    };
    for (w, h) in sizes {
        if out.len() > first && x + w > room {
            centre(&mut out[first..], high);
            first = out.len();
            y += high + down;
            (x, high) = (0, 0);
        }
        out.push(Rect::new(left + x as i32, top + y as i32, w, h));
        x += w + across;
        high = high.max(h);
    }
    centre(&mut out[first..], high);
    (out, y + high)
}
impl ChatScene {
    /// Whether the pointer is on `r` of the pane with nothing over it, for
    /// what is painted differently while a row or a tile is pointed at.
    pub(super) fn sheet_points_at(&self, r: Rect) -> bool {
        let s = &self.sheet;
        let covered = s.confirm.is_some() || s.menu.is_some() || s.picks.over || s.colour.is_some();
        !covered && self.pointer.is_some_and(|(x, y)| r.contains(x, y))
    }
}
/// A button by its name, with whether it is open and what it then shows, for
/// one that opens.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Said {
    pub name: String,
    pub open: Option<bool>,
    pub detail: String,
    /// Whether it is picked, for one choice of a group.
    pub chosen: Option<bool>,
    /// Whether it is ticked, for a checkbox.
    pub ticked: Option<bool>,
    /// It cannot be used now.
    pub off: bool,
}
