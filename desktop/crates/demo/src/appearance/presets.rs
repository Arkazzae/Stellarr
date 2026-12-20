//! Dark roles from design/themes.ts and sRGB conversions of the OKLCH
//! ramps in styles/themes/{palettes,recipe}.css. Each row is room,
//! sidebar, field, divider, ink, muted, accessible faint, hover and canvas.
pub(super) struct Preset {
    pub label: &'static str,
    pub accent: u32,
    pub dark: [u32; 9],
    pub light: [u32; 9],
    pub success: u32,
    pub danger: u32,
}
pub(super) const PRESETS: [Preset; 6] = [
    Preset {
        label: "Midnight",
        accent: 0x6f65d1,
        dark: [
            0x222327, 0x18181b, 0x1e1f23, 0x292e39, 0xf3f4f6, 0xb9bec9, 0x9aa0ad, 0x27272a,
            0x09090b,
        ],
        light: [
            0xfdfdff, 0xf2f3f7, 0xebecf2, 0xccced6, 0x1c1e24, 0x50525a, 0x61636d, 0xe6e7ed,
            0xf6f6f9,
        ],
        success: 0x3dd68c,
        danger: 0xf2555a,
    },
    Preset {
        label: "Slate",
        accent: 0x6f65d1,
        dark: [
            0x2b2d31, 0x1e1f22, 0x232428, 0x3f4147, 0xf2f3f5, 0xb5bac1, 0xafb3bb, 0x35373c,
            0x111214,
        ],
        light: [
            0xfdfdff, 0xf2f3f8, 0xeaedf3, 0xcbced8, 0x1b1e25, 0x4f525c, 0x5f636f, 0xe4e7ee,
            0xf5f7fa,
        ],
        success: 0x23a559,
        danger: 0xf23f42,
    },
    Preset {
        label: "Evergreen",
        accent: 0x1db954,
        dark: [
            0x1a1a1a, 0x121212, 0x161616, 0x282828, 0xe8e8e8, 0xa7a7a7, 0xa0a0a0, 0x282828,
            0x0a0a0a,
        ],
        light: [
            0xfdfdfd, 0xf3f3f3, 0xededed, 0xcecece, 0x1e1e1e, 0x525252, 0x636363, 0xe7e7e7,
            0xf7f7f7,
        ],
        success: 0x1db954,
        danger: 0xe91429,
    },
    Preset {
        label: "Harbor",
        accent: 0x1a9fff,
        dark: [
            0x1b2838, 0x171a21, 0x192330, 0x2a475e, 0xf1f1f1, 0xc7d5e0, 0xd1d9df, 0x2a475e,
            0x0e1116,
        ],
        light: [
            0xfafeff, 0xebf4ff, 0xe2eefe, 0xbcd1eb, 0x0f1f32, 0x3f546e, 0x4c6584, 0xdae9fb,
            0xf0f8ff,
        ],
        success: 0x75b022,
        danger: 0xd94126,
    },
    Preset {
        label: "Amethyst",
        accent: 0x9146ff,
        dark: [
            0x18181b, 0x0e0e10, 0x141418, 0x35353b, 0xefeff1, 0xadadb8, 0xa4a4ae, 0x26262c,
            0x0a0a0c,
        ],
        light: [
            0xfdfdfe, 0xf3f3f6, 0xececf0, 0xceced4, 0x1e1e22, 0x525258, 0x62626a, 0xe7e7eb,
            0xf6f6f9,
        ],
        success: 0x00f593,
        danger: 0xeb0400,
    },
    Preset {
        label: "Ink",
        accent: 0x58a6ff,
        dark: [
            0x161b22, 0x0d1117, 0x121820, 0x30363d, 0xf0f6fc, 0xb1bac4, 0xa8b1bb, 0x1f2937,
            0x010409,
        ],
        light: [
            0xfcfeff, 0xeff4fa, 0xe7edf6, 0xc5cfde, 0x171e29, 0x495362, 0x586476, 0xe1e8f2,
            0xf3f7fc,
        ],
        success: 0x3fb950,
        danger: 0xf85149,
    },
];
