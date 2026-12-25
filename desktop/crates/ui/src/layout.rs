//! Geometry shared by drawing, hit testing and sequential focus traversal.
use crate::paint::Rect;

impl Rect {
    pub fn contains(self, x: i32, y: i32) -> bool {
        x >= self.x
            && y >= self.y
            && x.abs_diff(self.x) < self.width
            && y.abs_diff(self.y) < self.height
    }

    /// Divide a row into adjacent columns, distributing remainder pixels.
    pub fn columns<const N: usize>(self) -> [Rect; N] {
        let edge = |i: usize| (self.width as u64 * i as u64 / N as u64) as u32;
        std::array::from_fn(|i| {
            Rect::new(
                self.x.saturating_add_unsigned(edge(i)),
                self.y,
                edge(i + 1) - edge(i),
                self.height,
            )
        })
    }
}

/// Controls in reading order. Later entries win overlapping hits.
pub struct Layout<T, const N: usize>(pub [(T, Rect); N]);

impl<T: Copy + Eq, const N: usize> Layout<T, N> {
    pub fn hit(&self, x: i32, y: i32) -> Option<T> {
        self.0
            .iter()
            .rev()
            .find(|(_, r)| r.contains(x, y))
            .map(|&(id, _)| id)
    }

    pub fn next(&self, current: Option<T>, reverse: bool) -> Option<T> {
        let mut order = self
            .0
            .iter()
            .filter(|(_, r)| r.width > 0 && r.height > 0)
            .map(|&(id, _)| id);
        fn step<T: Copy + Eq>(mut order: impl Iterator<Item = T>, current: Option<T>) -> Option<T> {
            let first = order.next()?;
            let mut last = first;
            for id in order {
                if Some(last) == current {
                    return Some(id);
                }
                last = id;
            }
            Some(first)
        }
        if reverse {
            step(order.rev(), current)
        } else {
            step(&mut order, current)
        }
    }
}

#[test]
fn edges_and_empty_controls() {
    let [a, b, c] = Rect::new(-1, 0, 5, 4).columns();
    let controls = Layout([(1, a), (2, b), (3, c), (4, Rect::default())]);
    assert_eq!(controls.hit(0, 0), Some(2));
    assert_eq!(controls.hit(3, 3), Some(3));
    assert_eq!(controls.hit(4, 0), None);
    assert_eq!(controls.next(Some(1), true), Some(3));
    assert_eq!(controls.next(Some(3), false), Some(1));
}
