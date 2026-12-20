//! sRGB, matching design/colour.ts. Keep channels unrounded until encoding.
use super::custom::Custom;
type Pixel = [f64; 3];
fn linear(x: f64) -> f64 {
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}
fn lum(c: Pixel) -> f64 {
    let [r, g, b] = c.map(linear);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}
fn pack(c: Pixel) -> u32 {
    c.into_iter()
        .fold(0, |v, x| v << 8 | (x.clamp(0., 1.) * 255.).round() as u32)
}
fn blend(top: u32, bottom: Pixel) -> Pixel {
    let a = (top & 255) as f64 / 255.;
    std::array::from_fn(|i| ((top >> (24 - 8 * i)) & 255) as f64 / 255. * a + bottom[i] * (1. - a))
}
fn tint([r, g, b]: Pixel) -> (u16, u16) {
    let [r, g, b] = [r, g, b].map(linear);
    let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
    let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
    let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
    let a = 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s;
    let b = 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s;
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
    let (a, b) = (a * c, b * c);
    let s = (l - 0.0894841775 * a - 1.291485548 * b).powi(3);
    let m = (l - 0.1055613458 * a - 0.0638541728 * b).powi(3);
    let l = (l + 0.3963377774 * a + 0.2158037573 * b).powi(3);
    pack(
        [
            4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
            -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
            -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s,
        ]
        .map(|x| {
            if x <= 0.0031308 {
                x * 12.92
            } else {
                1.055 * x.powf(1. / 2.4) - 0.055
            }
        }),
    )
}
impl Custom {
    pub(super) fn derived(&self) -> (u32, u16, u16) {
        let c = self.roles;
        let canvas = blend(c[0], [0.; 3]);
        let rising = lum(blend(c[8], canvas)) > lum(canvas);
        let near = c[..8]
            .iter()
            .map(|&x| blend(x, canvas))
            .reduce(|a, b| if (lum(b) > lum(a)) == rising { b } else { a })
            .unwrap();
        let n = lum(near);
        let start = blend(c[10], near);
        let end = blend(c[8], near);
        let mut faint = pack(end);
        for i in 0..=255 {
            let x = pack(std::array::from_fn(|j| {
                start[j] + (end[j] - start[j]) * (i as f64 / 255.)
            }));
            let y = lum(blend(x << 8 | 255, canvas));
            if (y.max(n) + 0.05) / (y.min(n) + 0.05) >= 4.5 {
                faint = x;
                break;
            }
        }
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
