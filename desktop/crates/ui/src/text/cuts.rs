//! The baked cuts. Text in a size and weight that is not here takes the
//! nearest cut, a pixel or two too narrow or too wide. To add one, add its
//! name and run `node desktop/tools/bake-font.mjs`, which reads this list
//! and writes a file for each name. Cuts that were there come out the same.
use super::{Cut, cut};

macro_rules! cuts {
    ($($name:literal)+) => {
        /// Every cut's size in half pixels and its weight, in glyph cache
        /// source order, see paint::ICON_SLOT.
        pub(super) const FACES: [(u16, u16); [$($name),+].len()] = [$(face($name)),+];
        pub(super) static CUTS: [Cut; FACES.len()] =
            [$(const { cut(include_bytes!(concat!($name, ".bin"))) }),+];
    };
}
// Size and weight, by size: every pair the web client sets text in on the
// screens this client has.
cuts! {
    "6-700"
    "7.5-700"
    "9-700"
    "9.5-700"
    "10-400" "10-600" "10-650" "10-700"
    "10.5-700"
    "11-400" "11-500" "11-550" "11-600" "11-650" "11-700"
    "11.5-600" "11.5-650"
    "12-400" "12-450" "12-500" "12-550" "12-600" "12-650" "12-700"
    "12.5-400" "12.5-550"
    "13-400" "13-450" "13-500" "13-550" "13-600" "13-650" "13-700"
    "13.5-400" "13.5-550" "13.5-600" "13.5-700"
    "14-400" "14-450" "14-500" "14-550" "14-600" "14-650" "14-700"
    "14.5-700"
    "15-400" "15-500" "15-550" "15-600" "15-650" "15-700"
    "16-400" "16-500" "16-550" "16-600" "16-650" "16-700"
    "16.5-400" "16.5-600" "16.5-700"
    "17-650" "17-700"
    "18-600" "18-650" "18-700"
    "19-600"
    "20-600" "20-650" "20-700"
    "21-700"
    "22-500"
    "24-600" "24-650" "24-700"
    "25-600"
    "28-600"
    "30-600"
}

/// "12.5-550" as 25 half pixels at 550.
const fn face(name: &str) -> (u16, u16) {
    let (name, mut i) = (name.as_bytes(), 0);
    let (mut size, mut half, mut weight) = (0, 0, 0);
    while name[i] != b'-' {
        if name[i] == b'.' {
            assert!(name[i + 1] == b'5');
            half = 1;
            i += 1;
        } else {
            size = size * 10 + (name[i] - b'0') as u16;
        }
        i += 1;
    }
    i += 1;
    while i < name.len() {
        weight = weight * 10 + (name[i] - b'0') as u16;
        i += 1;
    }
    (2 * size + half, weight)
}
