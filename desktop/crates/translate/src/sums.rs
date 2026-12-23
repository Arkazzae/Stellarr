//! The arithmetic most of a translation is spent on: sums of products of
//! bytes.
//!
//! The web's engine multiplies the numbers in pairs and adds each pair in 16
//! bits, where a sum that does not fit becomes the largest that does. That
//! can change a word, so it is done here in the same way on every processor,
//! though some could add without that limit: a message is to come out as it
//! does in the browser, and on one computer as on another.
//!
//! Each processor does it with its own instructions, 32 or 16 cells at once.
//! [`plain`] says in Rust what they do, and the tests hold them to it.

/// How many columns are worked on at once.
const COLUMNS: usize = 4;

/// The columns of a table, each `length` cells one after another: all of
/// them, or the chosen ones in their order. A multiple of four, and `length`
/// one of 32.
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
    #[cfg(target_arch = "x86_64")]
    x86::sums(rows, columns, out);
    #[cfg(target_arch = "aarch64")]
    neon::sums(rows, columns, out);
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    each(rows, columns, out, plain);
}

/// Has the sums of each row with four columns at a time worked out. The rows
/// stay in the processor's nearest memory while the columns pass by.
#[inline(always)]
fn each(
    rows: &[u8],
    columns: &Columns,
    out: &mut [i32],
    four: impl Fn(&[u8], [&[u8]; COLUMNS]) -> [i32; COLUMNS],
) {
    let count = columns.count();
    for first in (0..count).step_by(COLUMNS) {
        let cells = columns.four(first);
        let rows = rows.chunks_exact(columns.length);
        for (row, out) in rows.zip(out.chunks_exact_mut(count)) {
            out[first..first + COLUMNS].copy_from_slice(&four(row, cells));
        }
    }
}

/// A row's sums with four columns. Some 20 times slower than the others.
#[cfg(any(test, not(any(target_arch = "x86_64", target_arch = "aarch64"))))]
fn plain(row: &[u8], columns: [&[u8]; COLUMNS]) -> [i32; COLUMNS] {
    let product = |number: u8, cell: u8| i16::from(number) * i16::from(cell.cast_signed());
    columns.map(|column| {
        let pairs = row.as_chunks::<2>().0.iter().zip(column.as_chunks::<2>().0);
        pairs
            .map(|(&[a, b], &[v, w])| i32::from(product(a, v).saturating_add(product(b, w))))
            .fold(0, i32::wrapping_add)
    })
}

/// AVX2, which most processors have since 2013, or SSE2, which all have.
#[cfg(target_arch = "x86_64")]
mod x86 {
    use std::arch::x86_64::*;

    use super::{COLUMNS, Columns, each};

    pub fn sums(rows: &[u8], columns: &Columns, out: &mut [i32]) {
        if !is_x86_feature_detected!("avx2") {
            return sums_on_any(rows, columns, out);
        }
        // SAFETY: the processor has AVX2, which is all the function needs.
        #[allow(unsafe_code)]
        unsafe {
            sums_avx2(rows, columns, out);
        }
    }

    pub fn sums_on_any(rows: &[u8], columns: &Columns, out: &mut [i32]) {
        // SAFETY: SSE2 is a part of this architecture.
        #[allow(unsafe_code)]
        unsafe {
            sums_sse2(rows, columns, out);
        }
    }

    #[target_feature(enable = "avx2")]
    fn sums_avx2(rows: &[u8], columns: &Columns, out: &mut [i32]) {
        each(rows, columns, out, |row, columns| four_avx2(row, columns));
    }

    #[target_feature(enable = "avx2")]
    #[inline]
    fn four_avx2(row: &[u8], columns: [&[u8]; COLUMNS]) -> [i32; COLUMNS] {
        let row = row.as_chunks::<32>().0;
        let columns = columns.map(|column| &column.as_chunks::<32>().0[..row.len()]);
        let ones = _mm256_set1_epi16(1);
        let mut sums = [_mm256_setzero_si256(); COLUMNS];
        for (at, numbers) in row.iter().enumerate() {
            let numbers = load_avx2(numbers);
            for (sum, column) in sums.iter_mut().zip(columns) {
                let pairs = _mm256_maddubs_epi16(numbers, load_avx2(&column[at]));
                *sum = _mm256_add_epi32(*sum, _mm256_madd_epi16(pairs, ones));
            }
        }
        totals(sums.map(|sum| {
            let low = _mm256_castsi256_si128(sum);
            _mm_add_epi32(low, _mm256_extracti128_si256::<1>(sum))
        }))
    }

    #[target_feature(enable = "sse2")]
    fn sums_sse2(rows: &[u8], columns: &Columns, out: &mut [i32]) {
        each(rows, columns, out, |row, columns| four_sse2(row, columns));
    }

    #[target_feature(enable = "sse2")]
    #[inline]
    fn four_sse2(row: &[u8], columns: [&[u8]; COLUMNS]) -> [i32; COLUMNS] {
        let row = row.as_chunks::<16>().0;
        let columns = columns.map(|column| &column.as_chunks::<16>().0[..row.len()]);
        let ones = _mm_set1_epi16(1);
        let mut sums = [_mm_setzero_si128(); COLUMNS];
        for (at, numbers) in row.iter().enumerate() {
            // Two neighbours are the low and the high byte of 16 bits. The
            // numbers are not signed, the cells are.
            let numbers = load_sse2(numbers);
            let evens = _mm_and_si128(numbers, _mm_set1_epi16(0xff));
            let odds = _mm_srli_epi16::<8>(numbers);
            for (sum, column) in sums.iter_mut().zip(columns) {
                let cells = load_sse2(&column[at]);
                let even = _mm_srai_epi16::<8>(_mm_slli_epi16::<8>(cells));
                let even = _mm_mullo_epi16(evens, even);
                let odd = _mm_mullo_epi16(odds, _mm_srai_epi16::<8>(cells));
                let pairs = _mm_adds_epi16(even, odd);
                *sum = _mm_add_epi32(*sum, _mm_madd_epi16(pairs, ones));
            }
        }
        totals(sums)
    }

    /// Adds up the four numbers of each.
    #[target_feature(enable = "sse2")]
    #[inline]
    fn totals([a, b, c, d]: [__m128i; COLUMNS]) -> [i32; COLUMNS] {
        let ab = _mm_add_epi32(_mm_unpacklo_epi32(a, b), _mm_unpackhi_epi32(a, b));
        let cd = _mm_add_epi32(_mm_unpacklo_epi32(c, d), _mm_unpackhi_epi32(c, d));
        let totals = _mm_add_epi32(_mm_unpacklo_epi64(ab, cd), _mm_unpackhi_epi64(ab, cd));
        let mut numbers = [0; COLUMNS];
        // SAFETY: writes 16 bytes, which `numbers` is, and asks for no
        // alignment.
        #[allow(unsafe_code)]
        unsafe {
            _mm_storeu_si128(numbers.as_mut_ptr().cast(), totals);
        }
        numbers
    }

    #[target_feature(enable = "sse2")]
    #[inline]
    fn load_sse2(cells: &[u8; 16]) -> __m128i {
        // SAFETY: reads 16 bytes, which `cells` is, and asks for no alignment.
        #[allow(unsafe_code)]
        unsafe {
            _mm_loadu_si128(cells.as_ptr().cast())
        }
    }

    #[target_feature(enable = "avx2")]
    #[inline]
    fn load_avx2(cells: &[u8; 32]) -> __m256i {
        // SAFETY: reads 32 bytes, which `cells` is, and asks for no alignment.
        #[allow(unsafe_code)]
        unsafe {
            _mm256_loadu_si256(cells.as_ptr().cast())
        }
    }
}

/// NEON, which every processor has that the app is built for.
#[cfg(target_arch = "aarch64")]
mod neon {
    use std::arch::aarch64::*;

    use super::{COLUMNS, Columns, each};

    pub fn sums(rows: &[u8], columns: &Columns, out: &mut [i32]) {
        // SAFETY: NEON is among what the app is built with for this
        // architecture on every system.
        #[allow(unsafe_code)]
        unsafe {
            sums_neon(rows, columns, out);
        }
    }

    #[target_feature(enable = "neon")]
    fn sums_neon(rows: &[u8], columns: &Columns, out: &mut [i32]) {
        each(rows, columns, out, |row, columns| four(row, columns));
    }

    #[target_feature(enable = "neon")]
    #[inline]
    fn four(row: &[u8], columns: [&[u8]; COLUMNS]) -> [i32; COLUMNS] {
        let row = row.as_chunks::<16>().0;
        let columns = columns.map(|column| &column.as_chunks::<16>().0[..row.len()]);
        let mut sums = [vdupq_n_s32(0); COLUMNS];
        for (at, numbers) in row.iter().enumerate() {
            // Two neighbours are the low and the high byte of 16 bits. The
            // numbers are not signed, the cells are.
            let numbers = vreinterpretq_u16_u8(load(numbers));
            let evens = vreinterpretq_s16_u16(vandq_u16(numbers, vdupq_n_u16(0xff)));
            let odds = vreinterpretq_s16_u16(vshrq_n_u16::<8>(numbers));
            for (sum, column) in sums.iter_mut().zip(columns) {
                let cells = vreinterpretq_s16_u8(load(&column[at]));
                let even = vmulq_s16(evens, vshrq_n_s16::<8>(vshlq_n_s16::<8>(cells)));
                let odd = vmulq_s16(odds, vshrq_n_s16::<8>(cells));
                *sum = vpadalq_s16(*sum, vqaddq_s16(even, odd));
            }
        }
        sums.map(|sum| vaddvq_s32(sum))
    }

    #[target_feature(enable = "neon")]
    #[inline]
    fn load(cells: &[u8; 16]) -> uint8x16_t {
        // SAFETY: reads 16 bytes, which `cells` is, and asks for no alignment.
        #[allow(unsafe_code)]
        unsafe {
            vld1q_u8(cells.as_ptr())
        }
    }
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

    /// What this processor's instructions make of random numbers and of the
    /// largest is what plain Rust makes of them.
    #[test]
    fn every_way_comes_to_the_same_sums() {
        let mut seed = 7u32;
        let mut random = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 24) as u8
        };
        for length in [32, 384, 1536] {
            for extreme in [false, true] {
                let mut bytes = |count: usize, extremes: [u8; 2]| -> Vec<u8> {
                    let one = |_| match random() {
                        byte if extreme => extremes[usize::from(byte % 2)],
                        byte => byte,
                    };
                    (0..count).map(one).collect()
                };
                let rows = bytes(3 * length, [0, 255]);
                let cells = bytes(8 * length, [0x80, 0x7f]);
                let columns = Columns {
                    cells: &cells,
                    length,
                    chosen: None,
                };
                let (mut out, mut expected) = ([0; 24], [0; 24]);
                each(&rows, &columns, &mut expected, plain);
                sums(&rows, &columns, &mut out);
                assert_eq!(out, expected, "{length} {extreme}");
                #[cfg(target_arch = "x86_64")]
                {
                    x86::sums_on_any(&rows, &columns, &mut out);
                    assert_eq!(out, expected, "SSE2, {length} {extreme}");
                }
            }
        }
    }
}
