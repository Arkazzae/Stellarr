//! Code cells after web CodeCells: one digits-only value shown a digit per
//! cell, the next empty cell ringed while the row has focus, and a wider gap
//! in the middle of a six-digit code. Typing, paste and Backspace edit the
//! single value; the caller keeps it digits only.
use super::*;

pub(super) const HEIGHT: u32 = 54;

pub(super) fn rects(r: Rect, count: usize) -> impl Iterator<Item = Rect> {
    let count = count.max(1) as u32;
    let split = count / 2;
    let extra = if count > 3 { 10 } else { 0 };
    let cell = r.width.saturating_sub(8 * (count - 1) + extra) / count;
    (0..count).map(move |i| {
        let x = r.x + (i * (cell + 8)) as i32 + if i >= split { extra as i32 } else { 0 };
        Rect::new(x, r.y, cell, r.height)
    })
}

pub(super) fn paint(
    s: &mut Surface,
    r: Rect,
    value: &str,
    count: usize,
    focused: bool,
    invalid: bool,
) {
    let filled = value.chars().count();
    for (i, (cell, digit)) in rects(r, count)
        .zip(value.chars().map(Some).chain(std::iter::repeat(None)))
        .enumerate()
    {
        let current = focused && i == filled.min(count - 1);
        if current && !invalid {
            s.rounded(
                Rect::new(cell.x - 3, cell.y - 3, cell.width + 6, cell.height + 6),
                13,
                rgb(31, 29, 54),
            );
        }
        s.rounded(cell, 10, FIELD);
        let (line, color) = if invalid {
            (2, pen::DANGER)
        } else if current {
            (2, BRAND)
        } else {
            (1, LINE)
        };
        s.border(cell, 10, line, color);
        if let Some(d) = digit {
            let mut buffer = [0; 4];
            let d = d.encode_utf8(&mut buffer);
            let tw = width(d, 20) as i32;
            draw(
                s,
                cell.x + (cell.width as i32 - tw) / 2,
                cell.y + 15,
                d,
                20,
                INK,
            );
        } else if current {
            s.fill(
                Rect::new(cell.x + cell.width as i32 / 2, cell.y + 16, 1, 22),
                INK,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cells_fit_the_row_and_split_six_in_the_middle() {
        let r = Rect::new(20, 0, 280, HEIGHT);
        let cells: Vec<Rect> = rects(r, 6).collect();
        assert_eq!(cells.len(), 6);
        assert!(cells[5].x + cells[5].width as i32 <= r.x + r.width as i32);
        assert_eq!(cells[3].x - (cells[2].x + cells[2].width as i32), 18);
        assert_eq!(cells[1].x - (cells[0].x + cells[0].width as i32), 8);
    }
}
