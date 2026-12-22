//! Vertical layout for a chat history. Heights and scroll positions use whole pixels.

use std::ops::Range;

/// Retains row geometry without requiring a widget for every message.
///
/// Rows run oldest to newest. Heights of zero become one pixel so every row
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
    pub fn new(heights: &[u32], viewport_height: u32) -> Self {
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
    pub fn refill(&mut self, heights: &[u32]) {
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
        self.older.total + self.newer.total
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

    fn row_at(&self, y: u64) -> usize {
        let split = self.older.rows.len();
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

    fn top(&self, index: usize) -> u64 {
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
        let y = i128::from(self.top(index)) + i128::from(self.lead) - i128::from(self.offset);
        y.clamp(i64::MIN.into(), i64::MAX.into()) as i64
    }

    /// Panics if the row is out of bounds.
    pub fn height(&self, index: usize) -> u32 {
        let split = self.older.rows.len();
        if index < split {
            self.older.rows[split - 1 - index]
        } else {
            self.newer.rows[index - split]
        }
    }

    /// Keeps the first visible row and its clipped pixel count, clamping
    /// to the row's last pixel if it shrinks. Following the end takes priority.
    /// Panics if the row is out of bounds.
    pub fn set_height(&mut self, index: usize, height: u32) {
        let old = self.height(index);
        let height = height.max(1);
        if old == height {
            return;
        }

        let following = self.offset == self.max_offset();
        let (top, passed) = (self.top(index), self.passed());
        if top + u64::from(old) <= passed {
            self.offset = self.offset - u64::from(old) + u64::from(height);
        } else if top < passed {
            self.offset = u64::from(self.lead) + passed.min(top + u64::from(height) - 1);
        }

        let split = self.older.rows.len();
        if index < split {
            self.older.set(split - 1 - index, height);
        } else {
            self.newer.set(index - split, height);
        }
        self.restore(following);
    }

    /// Short histories that fit entirely in the viewport also follow the end.
    pub fn append(&mut self, heights: &[u32]) {
        assert!(heights.len() <= u32::MAX as usize - self.len());
        let following = self.offset == self.max_offset();
        self.newer.extend(heights.iter().copied());
        self.restore(following);
    }

    /// Inserts an oldest-first page while keeping existing messages in place.
    pub fn prepend(&mut self, heights: &[u32]) {
        assert!(heights.len() <= u32::MAX as usize - self.len());
        let following = self.offset == self.max_offset();
        let previous = self.older.total;
        self.older.extend(heights.iter().rev().copied());
        self.offset += self.older.total - previous;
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
    pub fn reflow(&mut self, heights: &[u32], viewport: u32) {
        assert_eq!(self.len(), heights.len());
        let mut next = Self::new(heights, viewport).padded((self.lead, self.tail));
        if self.offset != self.max_offset() {
            let (passed, rows) = (self.passed(), self.rows_height());
            next.scroll_to(if passed == 0 {
                self.offset
            } else if passed < rows {
                let row = self.row_at(passed);
                let clipped = (passed - self.top(row)).min(u64::from(next.height(row) - 1));
                u64::from(self.lead) + next.top(row) + clipped
            } else {
                self.offset - rows + next.rows_height()
            });
        }
        *self = next;
    }

    fn restore(&mut self, following: bool) {
        if following {
            self.scroll_to_end();
        } else {
            self.scroll_to(self.offset);
        }
    }
}

/// Zero-based Fenwick tree. The sum at i covers [i & (i + 1), i].
#[derive(Debug, Default)]
struct Heights {
    rows: Vec<u32>,
    sums: Vec<u64>,
    total: u64,
}

impl Heights {
    fn extend(&mut self, heights: impl ExactSizeIterator<Item = u32>) {
        self.rows.reserve(heights.len());
        self.sums.reserve(heights.len());
        for height in heights {
            let height = height.max(1);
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
