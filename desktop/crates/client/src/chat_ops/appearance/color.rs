//! sRGB, matching design/colour.ts. Keep channels unrounded until encoding.
use super::custom::Custom;
pub(super) type Pixel = [f64; 3];
/// Both ways mirrored below zero, where colours outside sRGB lie.
pub(super) fn linear(x: f64) -> f64 {
    if x.abs() <= 0.04045 {
        x / 12.92
    } else {
        ((x.abs() + 0.055) / 1.055).powf(2.4).copysign(x)
    }
}
pub(super) fn encoded(x: f64) -> f64 {
    if x.abs() <= 0.0031308 {
        x * 12.92
    } else {
        (1.055 * x.abs().powf(1. / 2.4) - 0.055).copysign(x)
    }
}
pub(super) fn lum(c: Pixel) -> f64 {
    let [r, g, b] = c.map(linear);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}
pub(super) fn pack(c: Pixel) -> u32 {
    c.into_iter()
        .fold(0, |v, x| v << 8 | (x.clamp(0., 1.) * 255.).round() as u32)
}
pub(super) fn blend(top: u32, bottom: Pixel) -> Pixel {
    let a = (top & 255) as f64 / 255.;
    std::array::from_fn(|i| ((top >> (24 - 8 * i)) & 255) as f64 / 255. * a + bottom[i] * (1. - a))
}
pub(super) fn solid(c: u32) -> Pixel {
    blend(c << 8 | 255, [0.; 3])
}
/// `start` moved toward `end` until small text in it reads on `near`, as
/// `deriveFaint` does.
pub(super) fn legible(start: Pixel, end: Pixel, near: Pixel) -> u32 {
    let n = lum(near);
    (0..=255)
        .map(|i| {
            pack(std::array::from_fn(|j| {
                start[j] + (end[j] - start[j]) * (f64::from(i) / 255.)
            }))
        })
        .find(|&x| {
            let y = lum(solid(x));
            (y.max(n) + 0.05) / (y.min(n) + 0.05) >= 4.5
        })
        .unwrap_or_else(|| pack(end))
}
/// sRGB to OKLab's lightness and two axes.
fn lab(c: Pixel) -> Pixel {
    oklab(c.map(linear))
}
/// The same from linear light.
pub(super) fn oklab([r, g, b]: Pixel) -> Pixel {
    let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
    let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
    let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
    [
        0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s,
        1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s,
        0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s,
    ]
}
fn tint(c: Pixel) -> (u16, u16) {
    let [_, a, b] = lab(c);
    let c = a.hypot(b);
    if c < 0.002 {
        (0, 0)
    } else {
        (
            (b.atan2(a).to_degrees() + 360.).round() as u16 % 360,
            (c / 0.0008).round().min(200.) as u16,
        )
    }
}
fn light(h: f64, c: f64, l: f64) -> u32 {
    let (b, a) = h.to_radians().sin_cos();
    pack(from_lab([l, a * c, b * c]))
}
/// A colour the server names for a person, such as `oklch(0.58 0.14 264)` or
/// `#5b6ee1`, as 0xrrggbb.
pub fn css(text: &str) -> Option<u32> {
    let text = text.trim();
    if let Some(hex) = text.strip_prefix('#') {
        let value = u32::from_str_radix(hex, 16).ok()?;
        return match hex.len() {
            3 => Some((0..3).fold(0, |v, i| (v << 8) | (((value >> (8 - 4 * i)) & 15) * 17))),
            6 => Some(value),
            _ => None,
        };
    }
    let parts = text.strip_prefix("oklch(")?.strip_suffix(')')?;
    let mut parts = parts
        .split_whitespace()
        .map(|part| part.parse::<f64>().ok());
    let mut next = || parts.next().flatten().filter(|n| n.is_finite());
    let (l, c, h) = (next()?, next()?, next()?);
    Some(light(h, c, l))
}
fn from_lab(c: Pixel) -> Pixel {
    from_oklab(c).map(encoded)
}
/// OKLab to linear light.
pub(super) fn from_oklab([l, a, b]: Pixel) -> Pixel {
    let s = (l - 0.0894841775 * a - 1.291485548 * b).powi(3);
    let m = (l - 0.1055613458 * a - 0.0638541728 * b).powi(3);
    let l = (l + 0.3963377774 * a + 0.2158037573 * b).powi(3);
    [
        4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
        -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
        -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s,
    ]
}
/// The recipe's `oklch(l calc(ch * var(--c-neutral)) var(--h-neutral))`,
/// `l` and `ch` in thousandths and `tint`, the `--c-neutral`, in tenths.
pub fn neutral((hue, tint): (u16, u16), l: u16, ch: u16) -> u32 {
    light(
        f64::from(hue),
        f64::from(tint) * f64::from(ch) / 10000.,
        f64::from(l) / 1000.,
    )
}
/// `color-mix(in oklab, a share%, b)`.
pub fn mixed(a: u32, share: u8, b: u32) -> u32 {
    let of = |c: u32| lab(solid(c));
    let (a, b, k) = (of(a), of(b), f64::from(share) / 100.);
    pack(from_lab(std::array::from_fn(|i| {
        a[i] * k + b[i] * (1. - k)
    })))
}
impl Custom {
    /// What the ramp leaves out: the subtle and the strong line with their
    /// opacity in the lowest byte, the faint swatch, the warning and the
    /// information colour.
    pub fn asides(&self) -> [u32; 5] {
        let c = self.roles;
        let room = blend(c[2], blend(c[0], [0.; 3]));
        let solid = |i: usize| pack(blend(c[i], room));
        [c[11], c[13], solid(10), solid(15), solid(17)]
    }
    /// The floating and the pressed surface.
    pub fn raised(&self) -> [u32; 2] {
        let canvas = blend(self.roles[0], [0.; 3]);
        [7, 6].map(|i| pack(blend(self.roles[i], canvas)))
    }
    /// `--surface-dark`, the same on both schemes.
    pub fn dark(&self) -> u32 {
        pack(blend(self.roles[1], blend(self.roles[0], [0.; 3])))
    }
    /// The hue and tint its light surfaces take, as [neutral] reads them.
    pub fn hue(&self) -> (u16, u16) {
        let (_, hue, tint) = self.derived();
        (hue, tint)
    }
    pub(super) fn derived(&self) -> (u32, u16, u16) {
        let c = self.roles;
        let canvas = blend(c[0], [0.; 3]);
        let rising = lum(blend(c[8], canvas)) > lum(canvas);
        let near = c[..8]
            .iter()
            .map(|&x| blend(x, canvas))
            .reduce(|a, b| if (lum(b) > lum(a)) == rising { b } else { a })
            .unwrap();
        let faint = legible(blend(c[10], near), blend(c[8], near), near);
        let (h, k) = tint(blend(c[2], canvas));
        (faint, h, k)
    }
    /// The nine native surface/text slots followed by success and danger.
    pub fn ramp(&self, is_light: bool) -> [u32; 11] {
        let c = self.roles;
        let canvas = blend(c[0], [0.; 3]);
        let room = blend(c[2], canvas);
        let bg = |i: usize| pack(blend(c[i], canvas));
        let fg = |i: usize| pack(blend(c[i], room));
        let (f, h, k) = self.derived();
        let mut ramp = [
            bg(2),
            bg(3),
            bg(4),
            fg(12),
            fg(8),
            fg(9),
            f,
            bg(5),
            pack(canvas),
            fg(14),
            fg(16),
        ];
        if is_light {
            for (slot, (l, ch)) in ramp.iter_mut().zip([
                (995, 2),
                (965, 5),
                (945, 7),
                (852, 12),
                (235, 12),
                (440, 14),
                (500, 16),
                (928, 8),
                (975, 4),
            ]) {
                *slot = light(h as f64, k as f64 * ch as f64 / 10000., l as f64 / 1000.);
            }
        }
        ramp
    }
}
