//! The blurred stand-in an uploader writes into a picture, at most 32
//! bytes of base64: a few cosine coefficients of its brightness, its two
//! colour channels and, when it has one, its transparency. The format and
//! its reasons are in the web's `lib/media/placeholder.ts`.

/// The longer side of the picture it decodes to.
const LONG: usize = 32;
const HEADER: usize = 12;

/// RGBA8, row after row.
pub struct Blur {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

struct Channel {
    /// Coefficients along the longer and the shorter side, the average
    /// included.
    long: usize,
    short: usize,
    average_bits: usize,
    bits: usize,
    signed: bool,
}
const LUMA: Channel = Channel {
    long: 8,
    short: 5,
    average_bits: 7,
    bits: 4,
    signed: false,
};
const CHROMA: Channel = Channel {
    long: 4,
    short: 3,
    average_bits: 6,
    bits: 4,
    signed: true,
};
const ALPHA: Channel = Channel {
    long: 4,
    short: 3,
    average_bits: 6,
    bits: 3,
    signed: false,
};

struct Bits<'a>(&'a [u8], usize);
impl Bits<'_> {
    fn read(&mut self, n: usize) -> usize {
        (0..n).fold(0, |value, _| {
            let bit = self.0[self.1 / 8] >> (7 - self.1 % 8) & 1;
            self.1 += 1;
            value << 1 | usize::from(bit)
        })
    }
}

/// The bits of a stand-in as they are written.
#[derive(Default)]
struct Out(Vec<u8>, usize);
impl Out {
    fn write(&mut self, value: usize, n: usize) {
        for bit in (0..n).rev() {
            if self.1.is_multiple_of(8) {
                self.0.push(0);
            }
            if value >> bit & 1 == 1 {
                *self.0.last_mut().unwrap() |= 0x80 >> (self.1 % 8);
            }
            self.1 += 1;
        }
    }
}

/// `k` half-waves across `size` places, at the middle of place `n`.
fn wave(k: usize, n: usize, size: usize) -> f64 {
    (std::f64::consts::PI * k as f64 * (n as f64 + 0.5) / size as f64).cos()
}

impl Channel {
    fn sides(&self, landscape: bool) -> (usize, usize) {
        if landscape {
            (self.long, self.short)
        } else {
            (self.short, self.long)
        }
    }
    /// Half-waves across the width and down the height, in stored order:
    /// the triangle where the energy of a picture lies, without the average.
    fn waves(&self, landscape: bool) -> impl Iterator<Item = (usize, usize)> {
        let (nx, ny) = self.sides(landscape);
        (0..ny)
            .flat_map(move |j| (0..nx).map(move |i| (i, j)))
            .filter(move |&(i, j)| (i, j) != (0, 0) && i * ny + j * nx < nx * ny)
    }
    fn size(&self, landscape: bool) -> usize {
        self.average_bits + 4 + self.waves(landscape).count() * self.bits
    }
}

/// The picture `text` describes, or none for text that is not one.
pub fn decode(text: &str) -> Option<Blur> {
    if text.len() > 44 {
        return None;
    }
    let bytes = data_encoding::BASE64.decode(text.as_bytes()).ok()?;
    if bytes.len() * 8 < HEADER {
        return None;
    }
    let mut bits = Bits(&bytes, 0);
    if bits.read(3) != 1 {
        return None;
    }
    let (transparent, landscape) = (bits.read(1) == 1, bits.read(1) == 1);
    let ratio = 2f64.powf(bits.read(7) as f64 / 127. * 4.);
    let channels = &[LUMA, CHROMA, CHROMA, ALPHA][..if transparent { 4 } else { 3 }];
    let size = HEADER + channels.iter().map(|c| c.size(landscape)).sum::<usize>();
    if bytes.len() != size.div_ceil(8) {
        return None;
    }
    let short = ((LONG as f64 / ratio).round() as usize).max(1);
    let (w, h) = if landscape {
        (LONG, short)
    } else {
        (short, LONG)
    };
    let mut planes = [const { Vec::new() }; 4];
    planes[3] = vec![1.; w * h];
    for (channel, plane) in channels.iter().zip(&mut planes) {
        let most = (1 << channel.average_bits) - 1;
        let average = bits.read(channel.average_bits) as f64 / f64::from(most)
            - if channel.signed { 0.5 } else { 0. };
        let scale = 2f64.powf((bits.read(4) as f64 - 15.) / 2.);
        let middle = (1 << (channel.bits - 1)) - 1;
        *plane = vec![average; w * h];
        for (i, j) in channel.waves(landscape) {
            let q = bits.read(channel.bits);
            if q == (1 << channel.bits) - 1 {
                return None;
            }
            let value = (q as f64 - middle as f64) / middle as f64 * scale;
            for (at, v) in plane.iter_mut().enumerate() {
                *v += value * wave(i, at % w, w) * wave(j, at / w, h);
            }
        }
    }
    if (size..bytes.len() * 8).any(|_| bits.read(1) == 1) {
        return None;
    }
    let [y, cb, cr, alpha] = planes;
    let rgba = (0..w * h)
        .flat_map(|p| {
            [
                y[p] + 1.402 * cr[p],
                y[p] - 0.344136 * cb[p] - 0.714136 * cr[p],
                y[p] + 1.772 * cb[p],
                alpha[p],
            ]
        })
        .map(|v| (v * 255.).round_ties_even() as u8)
        .collect();
    Some(Blur {
        width: w as u32,
        height: h as u32,
        rgba,
    })
}

/// The text that stands in for a picture of at most 64 by 64 px, `rgba` row
/// after row with its colours not multiplied by the transparency.
pub(crate) fn encode(w: u32, h: u32, rgba: &[u8]) -> Option<String> {
    let (w, h) = (w as usize, h as usize);
    if !(1..=64).contains(&w) || !(1..=64).contains(&h) || rgba.len() != 4 * w * h {
        return None;
    }
    let pixels = rgba.as_chunks::<4>().0;
    let transparent = pixels.iter().any(|p| p[3] < 255);
    // Colours nobody sees would tint the rest: they take the average of
    // what is seen.
    let seen: f64 = pixels.iter().map(|p| f64::from(p[3])).sum();
    let average = [0, 1, 2].map(|c| {
        let sum: f64 = pixels
            .iter()
            .map(|p| f64::from(p[c]) * f64::from(p[3]))
            .sum();
        if seen > 0. { sum / seen } else { 0. }
    });
    let mut planes = [const { Vec::new() }; 4];
    for p in pixels {
        let [r, g, b] = if p[3] == 0 {
            average
        } else {
            [p[0], p[1], p[2]].map(f64::from)
        };
        let y = (0.299 * r + 0.587 * g + 0.114 * b) / 255.;
        planes[0].push(y);
        planes[1].push((b / 255. - y) / 1.772);
        planes[2].push((r / 255. - y) / 1.402);
        planes[3].push(f64::from(p[3]) / 255.);
    }
    // The web's rounding: a half goes up.
    let whole = |v: f64, low: f64, high: f64| (v + 0.5).floor().clamp(low, high);
    let landscape = w >= h;
    let ratio = (w.max(h) as f64 / w.min(h) as f64).log2() / 4.;
    let mut out = Out::default();
    out.write(1, 3);
    out.write(transparent.into(), 1);
    out.write(landscape.into(), 1);
    out.write(whole(ratio * 127., 0., 127.) as usize, 7);
    let channels = &[LUMA, CHROMA, CHROMA, ALPHA][..if transparent { 4 } else { 3 }];
    for (channel, plane) in channels.iter().zip(&planes) {
        let strength = |i: usize, j: usize| {
            let sum: f64 = plane
                .chunks(w)
                .enumerate()
                .map(|(y, row)| {
                    let across: f64 = row.iter().enumerate().map(|(x, v)| v * wave(i, x, w)).sum();
                    across * wave(j, y, h)
                })
                .sum();
            let twice = |k: usize| if k == 0 { 1. } else { 2. };
            sum * twice(i) * twice(j) / (w * h) as f64
        };
        let most = f64::from((1 << channel.average_bits) - 1);
        let middle = strength(0, 0) + if channel.signed { 0.5 } else { 0. };
        out.write(
            whole(middle * most, 0., most) as usize,
            channel.average_bits,
        );
        let values: Vec<f64> = channel
            .waves(landscape)
            .map(|(i, j)| strength(i, j))
            .collect();
        let largest = values.iter().fold(0f64, |a, v| a.max(v.abs()));
        let scale = if largest > 0. {
            (15. + 2. * largest.log2() - 1e-9).ceil().clamp(0., 15.)
        } else {
            0.
        };
        out.write(scale as usize, 4);
        let half = f64::from((1 << (channel.bits - 1)) - 1);
        let unit = 2f64.powf((scale - 15.) / 2.);
        for v in values {
            let q = whole(v / unit * half, -half, half) + half;
            out.write(q as usize, channel.bits);
        }
    }
    Some(data_encoding::BASE64.encode(&out.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Written and read back by the web's own codec: a wide opaque picture
    /// and a tall one that is see-through below its middle.
    #[test]
    fn a_stand_in_is_the_picture_the_web_draws() {
        let cases = [
            (
                "KaVyTs7u4u7u7u7u7O7u8t48S7u81i7S7u4=",
                (32, 18),
                [
                    [1, 8, 196, 255],
                    [233, 10, 57, 255],
                    [13, 110, 195, 255],
                    [246, 111, 56, 255],
                    [125, 63, 123, 255],
                ],
            ),
            (
                "MgU2zu5O7u7u7O7u7u7u88m+u7vC1Q+O7vFOt5ttAA==",
                (16, 32),
                [
                    [28, 0, 97, 251],
                    [28, 14, 179, 251],
                    [29, 185, 93, 81],
                    [29, 200, 175, 81],
                    [28, 102, 140, 153],
                ],
            ),
        ];
        for (text, (w, h), want) in &cases {
            let blur = decode(text).unwrap();
            assert_eq!((blur.width, blur.height), (*w, *h));
            let at = |x: u32, y: u32| {
                let k = 4 * (y * w + x) as usize;
                <[u8; 4]>::try_from(&blur.rgba[k..k + 4]).unwrap()
            };
            let got = [
                at(0, 0),
                at(w - 1, 0),
                at(0, h - 1),
                at(w - 1, h - 1),
                at(w / 2, h / 2),
            ];
            assert_eq!(got, *want);
        }
        // The same two pictures written here give the same text.
        type Color = fn(f64, f64) -> [f64; 4];
        let pictures: [(u32, u32, Color); 2] = [
            (64, 36, |x, y| [255. * x, 120. * y, 200. - 150. * x, 255.]),
            (24, 48, |x, y| {
                [
                    30.,
                    200. * y,
                    90. + 100. * x,
                    if y < 0.5 { 255. } else { 80. },
                ]
            }),
        ];
        for ((w, h, color), (text, ..)) in pictures.into_iter().zip(cases) {
            let rgba: Vec<u8> = (0..w * h)
                .flat_map(|p| {
                    color(
                        f64::from(p % w) / f64::from(w),
                        f64::from(p / w) / f64::from(h),
                    )
                })
                .map(|v| v.round_ties_even() as u8)
                .collect();
            assert_eq!(encode(w, h, &rgba).as_deref(), Some(text));
        }
        // Another version, a length its header does not call for, and text
        // that is not base64 draw nothing.
        for text in [
            "",
            "AAAA",
            "aaVyTs7u4u7u7u7u7O7u8t48S7u81i7S7u4=",
            "KaVyTs7u",
            "?",
        ] {
            assert!(decode(text).is_none(), "{text}");
        }
    }
}
