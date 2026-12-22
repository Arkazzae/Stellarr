//! A key's place as the engine takes it on macOS: the key's USB code, page 7
//! of the HID usage tables, which is how Chromium names places everywhere.

/// The Linux input codes of the USB codes from 4 on, 0 where the app has no
/// such key.
const INPUTS: [u8; 112] = [
    // a to z, 1 to 0.
    30, 48, 46, 32, 18, 33, 34, 35, 23, 36, 37, 38, 50, 49, 24, 25, 16, 19, 31, 20, 22, 47, 17, 45,
    21, 44, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11,
    // Enter, Escape, Backspace, Tab, Space, then the marks around them.
    28, 1, 14, 15, 57, 12, 13, 26, 27, 43, 0, 39, 40, 41, 51, 52, 53,
    // Caps Lock, F1 to F12, the keys between them and the number pad, and the
    // pad itself from Num Lock on.
    58, 59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 87, 88, 99, 70, 119, 110, 102, 104, 111, 107, 109,
    106, 105, 108, 103, 69, 98, 55, 74, 78, 96, 79, 80, 81, 75, 76, 77, 71, 72, 73, 82, 83,
    // The second backslash, Menu, the pad's equals sign, F13 to F24.
    86, 127, 0, 117, 183, 184, 185, 186, 187, 188, 189, 190, 191, 192, 193, 194,
];

/// The USB code of the key with this Linux input code, 0 without one.
pub(super) fn code(input: u8) -> i32 {
    let usage = match input {
        0 => return 0,
        // Control, Shift, Alt and Meta, the left ones and then the right.
        29 => 0xe0,
        42 => 0xe1,
        56 => 0xe2,
        125 => 0xe3,
        97 => 0xe4,
        54 => 0xe5,
        100 => 0xe6,
        126 => 0xe7,
        // The pad's comma, and the keys Japanese keyboards add.
        121 => 0x85,
        89 => 0x87,
        124 => 0x89,
        _ => match INPUTS.iter().position(|i| *i == input) {
            Some(at) => 4 + at as i32,
            None => return 0,
        },
    };
    0x07_0000 | usage
}
