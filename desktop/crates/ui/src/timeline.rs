//! Vertical layout for a chat history. Rows are as tall as a browser lays them
//! out, in 1/64 px, and add up that way. Their edges are drawn on the nearest
//! pixel, and scroll positions are whole pixels.

use std::ops::{Add, Range};

/// A height in 1/64 px.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Tall(u32);

impl Tall {
    /// `px` whole pixels, at most 2^26 of them.
    pub const fn px(px: u32) -> Self {
        assert!(px < 1 << 26);
        Self(px << 6)
    }

    /// `parts` 1/64 px.
    pub const fn parts(parts: u32) -> Self {
        Self(parts)
    }

    /// In 1/64 px.
    pub const fn in_parts(self) -> u32 {
        self.0
    }

    /// The nearest number of whole pixels.
    pub const fn rounded(self) -> u32 {
        nearest(self.0 as u64) as u32
    }

    /// How far past that number it goes, or short of it, in 1/64 px.
    pub const fn past_pixel(self) -> i32 {
        self.0 as i32 - (self.rounded() << 6) as i32
    }

    /// `px` taller, or shorter, but never under nothing.
    pub fn grown(self, px: i32) -> Self {
        self.grown_parts(px << 6)
    }

    /// The same by `parts` 1/64 px.
    pub fn grown_parts(self, parts: i32) -> Self {
        Self(self.0.saturating_add_signed(parts))
    }
}

impl Add for Tall {
    type Output = Self;
    fn add(self, other: Self) -> Self {
        Self(self.0 + other.0)
    }
}

/// The pixel nearest to a place in 1/64 px, as a browser snaps an edge.
const fn nearest(parts: u64) -> u64 {
    (parts + 32) >> 6
}

/// Retains row geometry without requiring a widget for every message.
///
/// Rows run oldest to newest. Heights under one pixel become one so every row
/// can anchor a scroll position. At most `u32::MAX` rows are supported, keeping
/// every cumulative height representable in `u64`. Adding more panics.
///
/// Scrolling costs O(1). Finding visible rows, positioning a row and changing
/// its height cost O(log n) without allocation. Building the index costs O(n).
#[derive(Debug)]
pub struct Timeline {
    // Store older pages in reverse so both ends can grow by pushing.
    older: Heights,
    newer: Heights,
    offset: u64,
    viewport: u32,
    /// Empty space over the first row and under the last.
    lead: u32,
    tail: u32,
}

impl Timeline {
    /// Opens at the newest message.
    pub fn new(heights: &[Tall], viewport_height: u32) -> Self {
        let mut timeline = Self {
            older: Heights::default(),
            newer: Heights::default(),
            offset: 0,
            viewport: viewport_height,
            lead: 0,
            tail: 0,
        };
        timeline.append(heights);
        timeline
    }

    /// With `lead` empty pixels over the first row and `tail` under the
    /// last, which scroll along with the rows.
    pub fn padded(mut self, (lead, tail): (u32, u32)) -> Self {
        self.set_padding((lead, tail));
        self
    }

    /// Changes [Timeline::padded]'s space. The rows in view stay where they
    /// are unless the history is at one of its ends, where it stays.
    pub fn set_padding(&mut self, (lead, tail): (u32, u32)) {
        let following = self.offset == self.max_offset();
        if self.offset > 0 {
            self.offset = (self.offset + u64::from(lead)).saturating_sub(self.lead.into());
        }
        (self.lead, self.tail) = (lead, tail);
        self.restore(following);
    }

    /// Other rows in the same viewport with the same padding, opened at the
    /// newest.
    pub fn refill(&mut self, heights: &[Tall]) {
        *self = Self::new(heights, self.viewport).padded((self.lead, self.tail));
    }

    pub fn len(&self) -> usize {
        self.older.rows.len() + self.newer.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The furthest offset, with the newest message at the bottom.
    pub fn max_offset(&self) -> u64 {
        self.full_height().saturating_sub(self.viewport.into())
    }

    fn rows_height(&self) -> u64 {
        nearest(self.older.total + self.newer.total)
    }

    /// The rows and the space around them.
    pub fn full_height(&self) -> u64 {
        self.rows_height() + u64::from(self.lead) + u64::from(self.tail)
    }

    /// What a history that fits leaves free. It stands at the bottom, so
    /// its rows are this much lower than [Timeline::row_y] says.
    pub fn slack(&self) -> u32 {
        u64::from(self.viewport).saturating_sub(self.full_height()) as u32
    }

    /// Distance from the top of the history to the top of the viewport.
    pub fn offset(&self) -> u64 {
        self.offset
    }

    /// Positive deltas move toward newer messages.
    pub fn scroll_by(&mut self, delta: i64) {
        self.scroll_to(self.offset.saturating_add_signed(delta));
    }

    pub fn scroll_to(&mut self, y: u64) {
        self.offset = y.min(self.max_offset());
    }

    pub fn scroll_to_end(&mut self) {
        self.offset = self.max_offset();
    }

    /// The row drawn at pixel `y` of the rows.
    fn row_at(&self, y: u64) -> usize {
        let split = self.older.rows.len();
        // A row starts at `y` even when it is laid out up to half a pixel
        // under it.
        let y = (y << 6) + 31;
        if y < self.older.total {
            split - 1 - self.older.at(self.older.total - 1 - y)
        } else {
            split + self.newer.at(y - self.older.total)
        }
    }

    /// How much of the rows is over the viewport's top.
    fn passed(&self) -> u64 {
        self.offset.saturating_sub(self.lead.into())
    }

    /// Includes partially visible rows. An empty or zero-height view, or one
    /// with padding alone in it, returns 0..0.
    pub fn visible(&self) -> Range<usize> {
        let top = self.passed();
        let bottom = (self.offset + u64::from(self.viewport))
            .saturating_sub(self.lead.into())
            .min(self.rows_height());
        if self.viewport == 0 || bottom <= top {
            return 0..0;
        }
        self.row_at(top)..self.row_at(bottom - 1) + 1
    }

    /// Where the top of a row is drawn, from the top of the first one.
    fn top(&self, index: usize) -> u64 {
        nearest(self.laid_top(index))
    }

    /// The same in 1/64 px, as it is laid out.
    fn laid_top(&self, index: usize) -> u64 {
        let split = self.older.rows.len();
        if index < split {
            self.older.total - self.older.prefix(split - index)
        } else {
            self.older.total + self.newer.prefix(index - split)
        }
    }

    /// Viewport-relative top, saturated to i64. Index `len()` gives the
    /// last row's bottom edge. Larger indices panic.
    pub fn row_y(&self, index: usize) -> i64 {
        self.row_y_past(index, 0)
    }

    /// [Timeline::row_y] of what starts `rest` 1/64 px past the row's top, or
    /// before it: the pixel nearest to that place.
    pub fn row_y_past(&self, index: usize, rest: i32) -> i64 {
        let top = nearest(self.laid_top(index).saturating_add_signed(rest.into()));
        let y = i128::from(top) + i128::from(self.lead) - i128::from(self.offset);
        y.clamp(i64::MIN.into(), i64::MAX.into()) as i64
    }

    /// The same place as it is laid out, in pixels from the top of all that
    /// scrolls.
    pub fn place(&self, index: usize, rest: i32) -> f64 {
        let top = self.laid_top(index).saturating_add_signed(rest.into());
        f64::from(self.lead) + top as f64 / 64.
    }

    /// How tall all that scrolls is laid out, in pixels.
    pub fn laid_height(&self) -> f64 {
        self.place(self.len(), 0) + f64::from(self.tail)
    }

    /// How tall the row is drawn, from edge to edge: a pixel more or less
    /// than [Timeline::tall] where the fractions over it add up to one.
    /// Panics if the row is out of bounds.
    pub fn height(&self, index: usize) -> u32 {
        (self.top(index + 1) - self.top(index)) as u32
    }

    /// How tall the row is laid out. Panics if the row is out of bounds.
    pub fn tall(&self, index: usize) -> Tall {
        let split = self.older.rows.len();
        Tall(if index < split {
            self.older.rows[split - 1 - index]
        } else {
            self.newer.rows[index - split]
        })
    }

    /// Makes a change to the rows or the viewport that leaves their number
    /// as it is. Keeps the first visible row and its clipped pixel count,
    /// clamping to the row's last pixel if it shrinks, and what lies past
    /// the rows on either side. Following the end takes priority.
    fn holding(&mut self, change: impl FnOnce(&mut Self)) {
        let following = self.offset == self.max_offset();
        let (passed, rows) = (self.passed(), self.rows_height());
        let held = (passed < rows).then(|| {
            let row = self.row_at(passed);
            (row, passed - self.top(row))
        });
        change(self);
        if passed > 0 {
            self.offset = match held {
                Some((row, clipped)) => {
                    let last = u64::from(self.height(row)) - 1;
                    u64::from(self.lead) + self.top(row) + clipped.min(last)
                }
                None => self.offset - rows + self.rows_height(),
            };
        }
        self.restore(following);
    }

    /// Changes one row, see [Timeline::holding]. Panics if the row is out of
    /// bounds.
    pub fn set_height(&mut self, index: usize, height: Tall) {
        let height = height.max(Tall::px(1));
        if self.tall(index) == height {
            return;
        }
        self.holding(|t| {
            let split = t.older.rows.len();
            if index < split {
                t.older.set(split - 1 - index, height.0);
            } else {
                t.newer.set(index - split, height.0);
            }
        });
    }

    /// Short histories that fit entirely in the viewport also follow the end.
    pub fn append(&mut self, heights: &[Tall]) {
        assert!(heights.len() <= u32::MAX as usize - self.len());
        let following = self.offset == self.max_offset();
        self.newer.extend(heights.iter().copied());
        self.restore(following);
    }

    /// Inserts an oldest-first page while keeping existing messages in place.
    pub fn prepend(&mut self, heights: &[Tall]) {
        assert!(heights.len() <= u32::MAX as usize - self.len());
        let following = self.offset == self.max_offset();
        let passed = self.passed();
        let row = if passed < self.rows_height() {
            self.row_at(passed)
        } else {
            self.len()
        };
        let before = self.top(row);
        self.older.extend(heights.iter().rev().copied());
        self.offset += self.top(row + heights.len()) - before;
        self.restore(following);
    }

    /// Follows the end if already there, otherwise preserves the top pixel
    /// as far as the new scroll bounds permit.
    pub fn set_viewport_height(&mut self, height: u32) {
        let following = self.offset == self.max_offset();
        self.viewport = height;
        self.restore(following);
    }

    /// Rebuild all heights in linear time, keeping the top row anchored
    /// through reflow or following the end. Row count must remain unchanged.
    pub fn reflow(&mut self, heights: &[Tall], viewport: u32) {
        assert_eq!(self.len(), heights.len());
        self.holding(|t| {
            *t = Self {
                offset: t.offset,
                ..Self::new(heights, viewport).padded((t.lead, t.tail))
            }
        });
    }

    fn restore(&mut self, following: bool) {
        if following {
            self.scroll_to_end();
        } else {
            self.scroll_to(self.offset);
        }
    }
}

/// Zero-based Fenwick tree in 1/64 px. The sum at i covers [i & (i + 1), i].
#[derive(Debug, Default)]
struct Heights {
    rows: Vec<u32>,
    sums: Vec<u64>,
    total: u64,
}

impl Heights {
    fn extend(&mut self, heights: impl ExactSizeIterator<Item = Tall>) {
        self.rows.reserve(heights.len());
        self.sums.reserve(heights.len());
        for height in heights {
            let Tall(height) = height.max(Tall::px(1));
            let i = self.rows.len();
            let start = i & (i + 1);
            let mut sum = u64::from(height);
            // Merge completed subtrees immediately to the left.
            let mut end = i;
            while end > start {
                sum += self.sums[end - 1];
                end &= end - 1;
            }
            self.rows.push(height);
            self.sums.push(sum);
            self.total += u64::from(height);
        }
    }

    fn set(&mut self, mut i: usize, height: u32) {
        let old = u64::from(std::mem::replace(&mut self.rows[i], height));
        self.total = self.total - old + u64::from(height);
        while i < self.sums.len() {
            self.sums[i] = self.sums[i] - old + u64::from(height);
            i |= i + 1;
        }
    }

    fn prefix(&self, mut end: usize) -> u64 {
        let mut sum = 0;
        while end > 0 {
            sum += self.sums[end - 1];
            end &= end - 1;
        }
        sum
    }

    // Find the longest prefix with height <= y, consuming one bit per step.
    fn at(&self, mut y: u64) -> usize {
        debug_assert!(y < self.total);
        let mut step = 1usize << self.sums.len().ilog2();
        let mut count = 0;
        while step > 0 {
            let next = count + step;
            if next <= self.sums.len() && self.sums[next - 1] <= y {
                y -= self.sums[next - 1];
                count = next;
            }
            step >>= 1;
        }
        count
    }
}

#[cfg(test)]
mod tests;
