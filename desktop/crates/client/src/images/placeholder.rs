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
    let wave = |k: usize, n: usize, size: usize| {
        (std::f64::consts::PI * k as f64 * (n as f64 + 0.5) / size as f64).cos()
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
        for (text, (w, h), want) in cases {
            let blur = decode(text).unwrap();
            assert_eq!((blur.width, blur.height), (w, h));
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
            assert_eq!(got, want);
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
