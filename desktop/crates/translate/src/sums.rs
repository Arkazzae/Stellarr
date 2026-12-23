//! The arithmetic most of a translation is spent on: sums of products of
//! bytes.
//!
//! The web's engine multiplies the numbers in pairs and adds each pair in 16
//! bits, where a sum that does not fit becomes the largest that does. That
//! can change a word, so it is done here in the same way on every processor,
//! though some could add without that limit: a message is to come out as it
//! does in the browser, and on one computer as on another.

/// How many columns are worked on at once.
const COLUMNS: usize = 4;

/// The columns of a table, each `length` cells one after another: all of
/// them, or the chosen ones in their order. A multiple of four.
pub struct Columns<'a> {
    pub cells: &'a [u8],
    pub length: usize,
    pub chosen: Option<&'a [u32]>,
}

impl<'a> Columns<'a> {
    fn count(&self) -> usize {
        self.chosen
            .map_or(self.cells.len() / self.length, <[u32]>::len)
    }

    /// Four columns from this one on.
    fn four(&self, first: usize) -> [&'a [u8]; COLUMNS] {
        std::array::from_fn(|n| {
            let column = first + n;
            let column = self.chosen.map_or(column, |chosen| chosen[column] as usize);
            &self.cells[column * self.length..][..self.length]
        })
    }
}

/// For every row, of as many bytes as a column has cells, its sum with every
/// column. The cells are signed, the rows are not.
pub fn sums(rows: &[u8], columns: &Columns, out: &mut [i32]) {
    let count = columns.count();
    for first in (0..count).step_by(COLUMNS) {
        let four = columns.four(first);
        for (row, out) in rows
            .chunks_exact(columns.length)
            .zip(out.chunks_exact_mut(count))
        {
            out[first..first + COLUMNS].copy_from_slice(&plain(row, four));
        }
    }
}

fn plain(row: &[u8], columns: [&[u8]; COLUMNS]) -> [i32; COLUMNS] {
    let product = |number: u8, cell: u8| i16::from(number) * i16::from(cell.cast_signed());
    columns.map(|column| {
        let pairs = row.as_chunks::<2>().0.iter().zip(column.as_chunks::<2>().0);
        pairs
            .map(|(&[a, b], &[v, w])| i32::from(product(a, v).saturating_add(product(b, w))))
            .fold(0, i32::wrapping_add)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pair_that_does_not_fit_is_cut_off() {
        let mut rows = [0; 64];
        rows[0] = 254;
        rows[1] = 254;
        rows[2] = 3;
        rows[32..34].copy_from_slice(&[1, 2]);
        let mut cells = [0; 4 * 32];
        // The columns begin with 127 127 | 1, then with -127 -127 | -1, …
        cells[..3].copy_from_slice(&[127, 127, 1]);
        cells[32..35].copy_from_slice(&[129, 129, 255]);
        cells[64..67].copy_from_slice(&[127, 129, 2]);
        cells[96..98].copy_from_slice(&[1, 1]);
        let mut columns = Columns {
            cells: &cells,
            length: 32,
            chosen: None,
        };
        let mut out = [0; 8];
        sums(&rows, &columns, &mut out);
        assert_eq!(out, [32_770, -32_771, 6, 508, 381, -381, -127, 3]);
        columns.chosen = Some(&[3, 0, 0, 1]);
        sums(&rows, &columns, &mut out);
        assert_eq!(out, [508, 32_770, 32_770, -32_771, 3, 381, 381, -381]);
    }
}
