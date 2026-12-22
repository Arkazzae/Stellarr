//! Colours, gradients and typefaces out of a value whose variables are
//! already in place, the way a browser computes them. Colour spaces and
//! their conversions are CSS Color 4's, checked against Chromium.
use super::{
    super::color::{self, Pixel, encoded, linear, pack},
    sheet::{Part, commas, solid, trim},
};
use cssparser::color::{parse_hash_color, parse_named_color};
use std::{slice, sync::Arc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Flaw {
    /// Not a value of its kind. A browser drops it.
    Invalid,
    /// It may mean something that is not worked out here.
    Unsure,
}
use Flaw::{Invalid, Unsure};
pub(super) type Read<T> = Result<T, Flaw>;

/// What a value is read against.
#[derive(Clone, Copy)]
pub(super) struct Scene {
    pub dark: Option<bool>,
    /// What `currentcolor` stands for, when that is known.
    pub current: Option<Colour>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Space {
    Srgb,
    /// Hue in degrees, the rest in percent.
    Hsl,
    Hwb,
    LinearSrgb,
    P3,
    A98,
    ProPhoto,
    Rec2020,
    Xyz50,
    Xyz65,
    Lab,
    Lch,
    Oklab,
    Oklch,
}
use Space::*;

type Matrix = [Pixel; 3];
/// Linear light to XYZ, for D65 but in the ProPhoto one.
const SRGB_XYZ: Matrix = [
    [0.41239079926595934, 0.357584339383878, 0.1804807884018343],
    [0.21263900587151027, 0.715168678767756, 0.07219231536073371],
    [0.01933081871559182, 0.11919477979462598, 0.9505321522496607],
];
const P3_XYZ: Matrix = [
    [0.4865709486482162, 0.26566769316909306, 0.1982172852343625],
    [0.2289745640697488, 0.6917385218365064, 0.079286914093745],
    [0., 0.04511338185890264, 1.043944368900976],
];
const A98_XYZ: Matrix = [
    [0.5766690429101305, 0.1855582379065463, 0.1882286462349947],
    [0.29734497525053605, 0.6273635662554661, 0.07529145849399788],
    [0.02703136138641234, 0.07068885253582723, 0.9913375368376388],
];
const REC2020_XYZ: Matrix = [
    [0.6369580483012914, 0.14461690358620832, 0.1688809751641721],
    [0.2627002120112671, 0.6779980715188708, 0.05930171646986196],
    [0., 0.028072693049087428, 1.060985057710791],
];
const PROPHOTO_XYZ50: Matrix = [
    [0.7977666449006423, 0.13518129740053308, 0.0313477341283922],
    [0.2880748288194013, 0.711835234241873, 0.00008993693872564],
    [0., 0., 0.8251046025104602],
];
/// XYZ for D65 to XYZ for D50.
const D65_D50: Matrix = [
    [
        1.0479297925449969,
        0.022946870601609652,
        -0.05019226628920524,
    ],
    [
        0.02962780877005599,
        0.9904344267538799,
        -0.017073799063418826,
    ],
    [
        -0.009243040646204504,
        0.015055191490298152,
        0.7518742814281371,
    ],
];
const D50: Pixel = [0.3457 / 0.3585, 1., (1. - 0.3457 - 0.3585) / 0.3585];

fn times(m: &Matrix, v: Pixel) -> Pixel {
    m.map(|row| row[0] * v[0] + row[1] * v[1] + row[2] * v[2])
}
fn back(m: &Matrix, v: Pixel) -> Pixel {
    let cross = |a: Pixel, b: Pixel| -> Pixel {
        std::array::from_fn(|i| {
            let (j, k) = ((i + 1) % 3, (i + 2) % 3);
            a[j] * b[k] - a[k] * b[j]
        })
    };
    let columns = [cross(m[1], m[2]), cross(m[2], m[0]), cross(m[0], m[1])];
    let size: f64 = (0..3).map(|i| m[0][i] * columns[0][i]).sum();
    std::array::from_fn(|i| (0..3).map(|j| columns[j][i] * v[j]).sum::<f64>() / size)
}
/// A curve mirrored below zero.
fn mirrored(c: Pixel, curve: impl Fn(f64) -> f64) -> Pixel {
    c.map(|x| curve(x.abs()).copysign(x))
}

impl Space {
    /// Where the hue stands; 3 in a space without one.
    fn hue(self) -> usize {
        match self {
            Hsl | Hwb => 0,
            Lch | Oklch => 2,
            _ => 3,
        }
    }
    /// The space's colour in gamma-encoded sRGB, for the ways to write that.
    fn srgb(self, c: Pixel) -> Option<Pixel> {
        let [hue, a, b] = [c[0], c[1] / 100., c[2] / 100.];
        Some(match self {
            Srgb => c,
            Hsl => hsl(hue, a, b),
            Hwb if a + b >= 1. => [a / (a + b); 3],
            Hwb => hsl(hue, 1., 0.5).map(|x| x * (1. - a - b) + a),
            _ => return None,
        })
    }
    fn of_srgb(self, c: Pixel) -> Option<Pixel> {
        let (least, most) = (c[0].min(c[1]).min(c[2]), c[0].max(c[1]).max(c[2]));
        let (l, range) = ((least + most) / 2., most - least);
        let hue = match range {
            0. => 0.,
            _ if most == c[0] => (c[1] - c[2]) / range,
            _ if most == c[1] => (c[2] - c[0]) / range + 2.,
            _ => (c[0] - c[1]) / range + 4.,
        };
        let hue = (hue * 60.).rem_euclid(360.);
        Some(match self {
            Srgb => c,
            Hsl => {
                let room = l.min(1. - l);
                let s = if room == 0. { 0. } else { (most - l) / room };
                // Outside sRGB the saturation can come out negative.
                let hue = if s < 0. { (hue + 180.) % 360. } else { hue };
                [hue, s.abs() * 100., l * 100.]
            }
            Hwb => [hue, least * 100., (1. - most) * 100.],
            _ => return None,
        })
    }
    fn linear(self, c: Pixel) -> Pixel {
        let of_xyz = |c| back(&SRGB_XYZ, c);
        let of_xyz50 = |c| of_xyz(back(&D65_D50, c));
        let flat = |[l, chroma, hue]: Pixel| {
            let (sin, cos) = hue.to_radians().sin_cos();
            [l, chroma * cos, chroma * sin]
        };
        match self {
            Srgb | Hsl | Hwb => self.srgb(c).unwrap_or(c).map(linear),
            LinearSrgb => c,
            P3 => of_xyz(times(&P3_XYZ, c.map(linear))),
            A98 => of_xyz(times(&A98_XYZ, mirrored(c, |x| x.powf(563. / 256.)))),
            ProPhoto => {
                let c = mirrored(c, |x| if x < 16. / 512. { x / 16. } else { x.powf(1.8) });
                of_xyz50(times(&PROPHOTO_XYZ50, c))
            }
            Rec2020 => {
                let c = mirrored(c, |x| {
                    if x < REC2020_CUT * 4.5 {
                        x / 4.5
                    } else {
                        ((x + REC2020_SCALE - 1.) / REC2020_SCALE).powf(1. / 0.45)
                    }
                });
                of_xyz(times(&REC2020_XYZ, c))
            }
            Xyz50 => of_xyz50(c),
            Xyz65 => of_xyz(c),
            Lab => {
                let y = (c[0] + 16.) / 116.;
                let f = [y + c[1] / 500., y, y - c[2] / 200.];
                let cube = |f: f64| {
                    if f.powi(3) > 216. / 24389. {
                        f.powi(3)
                    } else {
                        (116. * f - 16.) * 27. / 24389.
                    }
                };
                of_xyz50(std::array::from_fn(|i| cube(f[i]) * D50[i]))
            }
            Lch => Lab.linear(flat(c)),
            Oklab => color::from_oklab(c),
            Oklch => color::from_oklab(flat(c)),
        }
    }
    fn of_linear(self, c: Pixel) -> Pixel {
        let xyz = times(&SRGB_XYZ, c);
        let xyz50 = times(&D65_D50, xyz);
        let round = |[l, a, b]: Pixel| [l, a.hypot(b), b.atan2(a).to_degrees().rem_euclid(360.)];
        match self {
            Srgb | Hsl | Hwb => {
                let c = c.map(encoded);
                self.of_srgb(c).unwrap_or(c)
            }
            LinearSrgb => c,
            P3 => back(&P3_XYZ, xyz).map(encoded),
            A98 => mirrored(back(&A98_XYZ, xyz), |x| x.powf(256. / 563.)),
            ProPhoto => mirrored(back(&PROPHOTO_XYZ50, xyz50), |x| {
                if x < 1. / 512. {
                    x * 16.
                } else {
                    x.powf(1. / 1.8)
                }
            }),
            Rec2020 => mirrored(back(&REC2020_XYZ, xyz), |x| {
                if x < REC2020_CUT {
                    x * 4.5
                } else {
                    REC2020_SCALE * x.powf(0.45) - (REC2020_SCALE - 1.)
                }
            }),
            Xyz50 => xyz50,
            Xyz65 => xyz,
            Lab => {
                let [x, y, z]: Pixel = std::array::from_fn(|i| {
                    let t = xyz50[i] / D50[i];
                    if t > 216. / 24389. {
                        t.cbrt()
                    } else {
                        (t * 24389. / 27. + 16.) / 116.
                    }
                });
                [116. * y - 16., 500. * (x - y), 200. * (y - z)]
            }
            Lch => round(Lab.of_linear(c)),
            Oklab => color::oklab(c),
            Oklch => round(color::oklab(c)),
        }
    }
}
const REC2020_SCALE: f64 = 1.09929682680944;
const REC2020_CUT: f64 = 0.018053968510807;
fn hsl(h: f64, s: f64, l: f64) -> Pixel {
    let a = s * l.min(1. - l);
    [0., 8., 4.].map(|n| {
        let k = (n + h / 30.).rem_euclid(12.);
        l - a * (k - 3.).min(9. - k).clamp(-1., 1.)
    })
}

/// A colour in the space it was written in. A channel is None where it was
/// `none` or, like the hue of a grey, says nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Colour {
    space: Space,
    channels: [Option<f64>; 3],
    alpha: Option<f64>,
}
impl Colour {
    pub fn srgb(c: Pixel, alpha: f64) -> Self {
        Self {
            space: Srgb,
            channels: c.map(Some),
            alpha: Some(alpha),
        }
    }
    fn plain(self) -> Pixel {
        self.channels.map(Option::unwrap_or_default)
    }
    fn to(self, space: Space) -> Self {
        if self.space == space {
            return self;
        }
        let c = self.plain();
        // The ways to write sRGB turn into each other without a detour that
        // would cost them their exact halves.
        let c = self
            .space
            .srgb(c)
            .and_then(|c| space.of_srgb(c))
            .unwrap_or_else(|| space.of_linear(self.space.linear(c)));
        let mut channels = c.map(Some);
        // Browsers draw the line at the same number in both, though Oklch's
        // chroma only goes to about 0.4: there it takes in most of the tinted
        // greys of an interface.
        let grey = match space {
            Hsl => c[1] < 1e-4,
            Hwb => c[1] + c[2] > 100. - 1e-4,
            Lch | Oklch => c[1] <= 0.02,
            _ => false,
        };
        let hueless = self.channels.get(self.space.hue()) == Some(&None);
        if let Some(hue) = channels.get_mut(space.hue())
            && (grey || hueless)
        {
            *hue = None;
        }
        Self {
            space,
            channels,
            alpha: self.alpha,
        }
    }
    /// Whether a channel other than the hue is `none`, and another space would
    /// have to know which of its own that is.
    fn lost(self, space: Space) -> bool {
        let hue = self.space.hue();
        self.space != space && (0..3).any(|i| i != hue && self.channels[i].is_none())
    }
    /// 0xrrggbbaa.
    pub fn packed(self) -> u32 {
        let alpha = (self.alpha.unwrap_or_default().clamp(0., 1.) * 255.).round();
        pack(self.to(Srgb).plain()) << 8 | alpha as u32
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Number,
    Percent,
    /// In degrees.
    Angle,
    /// In pixels, or not a number for a unit nothing here needs the size of.
    Length,
    /// A sum of a length and a percentage.
    Both,
    /// In dots per pixel.
    Resolution,
    Time,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Amount {
    pub value: f64,
    pub kind: Kind,
}
impl Amount {
    fn number(value: f64) -> Self {
        let kind = Kind::Number;
        Self { value, kind }
    }
    pub fn is_length(self) -> bool {
        matches!(self.kind, Kind::Length | Kind::Percent | Kind::Both) || self == Self::number(0.)
    }
    fn with(self, other: Self, join: impl Fn(f64, f64) -> f64) -> Read<Self> {
        if self.kind == other.kind {
            let value = join(self.value, other.value);
            return Ok(Self { value, ..self });
        }
        let mixes = |kind| matches!(kind, Kind::Length | Kind::Percent | Kind::Both);
        if mixes(self.kind) && mixes(other.kind) {
            let (value, kind) = (f64::NAN, Kind::Both);
            return Ok(Self { value, kind });
        }
        Err(Invalid)
    }
}
fn unit(value: f64, unit: &str) -> Read<Amount> {
    let (scale, kind) = match unit {
        "deg" => (1., Kind::Angle),
        "grad" => (0.9, Kind::Angle),
        "rad" => (180. / std::f64::consts::PI, Kind::Angle),
        "turn" => (360., Kind::Angle),
        "px" => (1., Kind::Length),
        "in" => (96., Kind::Length),
        "cm" => (96. / 2.54, Kind::Length),
        "mm" => (96. / 25.4, Kind::Length),
        "q" => (96. / 101.6, Kind::Length),
        "pt" => (4. / 3., Kind::Length),
        "pc" => (16., Kind::Length),
        // Of the page's own type and window.
        "em" | "rem" => (16., Kind::Length),
        "vw" => (12.8, Kind::Length),
        "vh" => (8., Kind::Length),
        "ex" | "ch" | "ic" | "cap" | "lh" | "rlh" | "vi" | "vb" | "vmin" | "vmax" | "svw"
        | "svh" | "lvw" | "lvh" | "dvw" | "dvh" | "cqw" | "cqh" | "cqi" | "cqb" | "cqmin"
        | "cqmax" => (f64::NAN, Kind::Length),
        "dppx" | "x" => (1., Kind::Resolution),
        "dpi" => (1. / 96., Kind::Resolution),
        "dpcm" => (2.54 / 96., Kind::Resolution),
        "s" | "ms" => (f64::NAN, Kind::Time),
        _ => return Err(Invalid),
    };
    let value = value * scale;
    Ok(Amount { value, kind })
}
type Names<'a> = &'a [(&'a str, f64)];
fn is_math(name: &str) -> bool {
    matches!(
        name,
        "calc"
            | "-webkit-calc"
            | "min"
            | "max"
            | "clamp"
            | "round"
            | "mod"
            | "rem"
            | "sin"
            | "cos"
            | "tan"
            | "asin"
            | "acos"
            | "atan"
            | "atan2"
            | "pow"
            | "sqrt"
            | "hypot"
            | "log"
            | "exp"
            | "abs"
            | "sign"
    )
}
/// A number with or without its unit, or the function that makes one.
pub(super) fn amount(part: &Part, names: Names) -> Read<Amount> {
    match part {
        Part::Number(value) => Ok(Amount::number(*value)),
        Part::Percent(value) => Ok(Amount {
            value: *value,
            kind: Kind::Percent,
        }),
        Part::Unit(value, name) => unit(*value, name),
        Part::Word(word) => {
            let named = |(name, _): &&(&str, f64)| word.eq_ignore_ascii_case(name);
            let (_, value) = names.iter().find(named).ok_or(Invalid)?;
            Ok(Amount::number(*value))
        }
        Part::Call(name, inner) if is_math(name) => {
            let mut found = math(name, inner, names)?;
            // Nothing sensible, such as 0 / 0, counts as nothing.
            if found.kind == Kind::Number && found.value.is_nan() {
                found.value = 0.;
            }
            Ok(found)
        }
        Part::Call(..) => Err(Unsure),
        _ => Err(Invalid),
    }
}
/// `a + b - c`, with the spaces those signs need.
fn sum(parts: &[Part], names: Names) -> Read<Amount> {
    let parts = trim(parts);
    let mut total: Option<Amount> = None;
    let (mut start, mut minus) = (0, false);
    for at in 0..=parts.len() {
        let sign = match parts.get(at) {
            Some(Part::Sign(sign @ ('+' | '-')))
                if at > 0
                    && parts[at - 1] == Part::Space
                    && parts.get(at + 1) == Some(&Part::Space) =>
            {
                Some(*sign)
            }
            Some(_) => continue,
            None => None,
        };
        let next = product(&parts[start..at], names)?;
        let join: fn(f64, f64) -> f64 = if minus { |a, b| a - b } else { |a, b| a + b };
        total = Some(match total {
            Some(total) => total.with(next, join)?,
            None => next,
        });
        (start, minus) = (at + 1, sign == Some('-'));
    }
    total.ok_or(Invalid)
}
fn product(parts: &[Part], names: Names) -> Read<Amount> {
    let mut total: Option<Amount> = None;
    let mut start = 0;
    let mut over = false;
    for at in 0..=parts.len() {
        let sign = match parts.get(at) {
            Some(Part::Sign(sign @ ('*' | '/'))) => Some(*sign),
            Some(_) => continue,
            None => None,
        };
        let [part] = trim(&parts[start..at]) else {
            return Err(Invalid);
        };
        let next = factor(part, names)?;
        total = Some(match total {
            None => next,
            Some(total) => {
                let value = if over {
                    total.value / next.value
                } else {
                    total.value * next.value
                };
                let kind = match (total.kind, next.kind) {
                    (kind, Kind::Number) => kind,
                    (Kind::Number, kind) if !over => kind,
                    (a, b) if over && a == b => Kind::Number,
                    _ => return Err(Invalid),
                };
                Amount { value, kind }
            }
        });
        (start, over) = (at + 1, sign == Some('/'));
    }
    total.ok_or(Invalid)
}
fn factor(part: &Part, names: Names) -> Read<Amount> {
    match part {
        Part::Round(inner) => sum(inner, names),
        Part::Word(word) => {
            let value = match &*word.to_ascii_lowercase() {
                "pi" => std::f64::consts::PI,
                "e" => std::f64::consts::E,
                "infinity" => f64::INFINITY,
                "-infinity" => f64::NEG_INFINITY,
                "nan" => f64::NAN,
                _ => return amount(part, names),
            };
            Ok(Amount::number(value))
        }
        _ => amount(part, names),
    }
}
fn math(name: &str, inner: &[Part], names: Names) -> Read<Amount> {
    let mut args: Vec<_> = commas(inner).collect();
    let word = |arg: &[Part], words: &[&str]| {
        words
            .iter()
            .position(|word| matches!(arg, [part] if part.is_word(word)))
    };
    let how = args
        .first()
        .and_then(|arg| word(arg, &["nearest", "up", "down", "to-zero"]))
        .filter(|_| name == "round");
    if how.is_some() {
        args.remove(0);
    }
    // An end left open, as in clamp(none, …).
    if name == "clamp" && args.iter().any(|arg| word(arg, &["none"]).is_some()) {
        return Err(Unsure);
    }
    let args = args
        .into_iter()
        .map(|arg| sum(arg, names))
        .collect::<Read<Vec<_>>>()?;
    let number = |value| Ok(Amount::number(value));
    let angle = |radians: f64| {
        Ok(Amount {
            value: radians.to_degrees(),
            kind: Kind::Angle,
        })
    };
    let plain = |found: &Amount| match found.kind {
        Kind::Number => Ok(found.value),
        _ => Err(Invalid),
    };
    let radians = |found: &Amount| match found.kind {
        Kind::Angle => Ok(found.value.to_radians()),
        _ => plain(found),
    };
    let fold = |join: fn(f64, f64) -> f64| {
        let (first, rest) = args.split_first().ok_or(Invalid)?;
        rest.iter()
            .try_fold(*first, |found, next| found.with(*next, join))
    };
    match (name, &args[..]) {
        ("calc" | "-webkit-calc", [value]) => Ok(*value),
        ("min", _) => fold(f64::min),
        ("max", _) => fold(f64::max),
        ("clamp", [least, value, most]) => least.with(value.with(*most, f64::min)?, f64::max),
        ("round", [value]) => number(rounded(plain(value)?, how)),
        ("round", [value, by]) => value.with(*by, |a, by| rounded(a / by, how) * by),
        ("mod", [a, b]) => a.with(*b, |a, b| a - b * (a / b).floor()),
        ("rem", [a, b]) => a.with(*b, |a, b| a % b),
        ("sin", [a]) => number(radians(a)?.sin()),
        ("cos", [a]) => number(radians(a)?.cos()),
        ("tan", [a]) => number(radians(a)?.tan()),
        ("asin", [a]) => angle(plain(a)?.asin()),
        ("acos", [a]) => angle(plain(a)?.acos()),
        ("atan", [a]) => angle(plain(a)?.atan()),
        ("atan2", [a, b]) => angle(a.with(*b, f64::atan2)?.value),
        ("pow", [a, b]) => number(plain(a)?.powf(plain(b)?)),
        ("sqrt", [a]) => number(plain(a)?.sqrt()),
        ("exp", [a]) => number(plain(a)?.exp()),
        ("log", [a]) => number(plain(a)?.ln()),
        ("log", [a, base]) => number(plain(a)?.ln() / plain(base)?.ln()),
        ("hypot", _) => fold(f64::hypot),
        ("abs", [a]) => a.with(*a, |a, _| a.abs()),
        ("sign", [a]) => number(if a.value == 0. { 0. } else { a.value.signum() }),
        _ => Err(Invalid),
    }
}
fn rounded(steps: f64, how: Option<usize>) -> f64 {
    match how {
        Some(1) => steps.ceil(),
        Some(2) => steps.floor(),
        Some(3) => steps.trunc(),
        _ => (steps + 0.5).floor(),
    }
}

/// Colours a system picks.
const SYSTEM: [&str; 19] = [
    "accentcolor",
    "accentcolortext",
    "activetext",
    "buttonborder",
    "buttonface",
    "buttontext",
    "canvas",
    "canvastext",
    "field",
    "fieldtext",
    "graytext",
    "highlight",
    "highlighttext",
    "linktext",
    "mark",
    "marktext",
    "selecteditem",
    "selecteditemtext",
    "visitedtext",
];
pub(super) fn colour(parts: &[Part], scene: Scene) -> Read<Colour> {
    let byte = |c: u8| f64::from(c) / 255.;
    match trim(parts) {
        [Part::Hash(text, _)] => match parse_hash_color(text.as_bytes()) {
            Ok((r, g, b, a)) => Ok(Colour::srgb([r, g, b].map(byte), a.into())),
            Err(()) => Err(Invalid),
        },
        [Part::Word(word)] => {
            let word = word.to_ascii_lowercase();
            match (&*word, parse_named_color(&word)) {
                ("transparent", _) => Ok(Colour::srgb([0.; 3], 0.)),
                ("currentcolor", _) => scene.current.ok_or(Unsure),
                (_, Ok((r, g, b))) => Ok(Colour::srgb([r, g, b].map(byte), 1.)),
                (word, _) if SYSTEM.contains(&word) => Err(Unsure),
                _ => Err(Invalid),
            }
        }
        [Part::Call(name, inner)] => function(name, inner, scene),
        _ => Err(Invalid),
    }
}
/// How a space's channels are written.
struct Form {
    space: Space,
    names: [&'static str; 3],
    /// The number that 100% of each stands for.
    whole: [f64; 3],
}
fn form(space: Space) -> Form {
    let (names, whole) = match space {
        Srgb => (["r", "g", "b"], [255.; 3]),
        Hsl => (["h", "s", "l"], [100.; 3]),
        Hwb => (["h", "w", "b"], [100.; 3]),
        Lab => (["l", "a", "b"], [100., 125., 125.]),
        Lch => (["l", "c", "h"], [100., 150., 0.]),
        Oklab => (["l", "a", "b"], [1., 0.4, 0.4]),
        Oklch => (["l", "c", "h"], [1., 0.4, 0.]),
        Xyz50 | Xyz65 => (["x", "y", "z"], [1.; 3]),
        LinearSrgb | P3 | A98 | ProPhoto | Rec2020 => (["r", "g", "b"], [1.; 3]),
    };
    Form {
        space,
        names,
        whole,
    }
}
/// The spaces `color()` and `color-mix()` name alike.
fn named(space: &Part) -> Option<Space> {
    let Part::Word(name) = space else {
        return None;
    };
    Some(match &*name.to_ascii_lowercase() {
        "srgb" => Srgb,
        "srgb-linear" => LinearSrgb,
        "display-p3" => P3,
        "a98-rgb" => A98,
        "prophoto-rgb" => ProPhoto,
        "rec2020" => Rec2020,
        "xyz" | "xyz-d65" => Xyz65,
        "xyz-d50" => Xyz50,
        _ => return None,
    })
}
fn function(name: &str, inner: &[Part], scene: Scene) -> Read<Colour> {
    let space = match name {
        "rgb" | "rgba" => Srgb,
        "hsl" | "hsla" => Hsl,
        "hwb" => Hwb,
        "lab" => Lab,
        "lch" => Lch,
        "oklab" => Oklab,
        "oklch" => Oklch,
        "color" => Xyz65,
        "color-mix" => return mix(inner, scene),
        "light-dark" => {
            let both: Vec<_> = commas(inner).map(|parts| colour(parts, scene)).collect();
            return match both[..] {
                [Err(Invalid), _] | [_, Err(Invalid)] => Err(Invalid),
                [light, dark] => match scene.dark {
                    Some(true) => dark,
                    Some(false) => light,
                    None => Err(Unsure),
                },
                _ => Err(Invalid),
            };
        }
        name if is_math(name) || name.ends_with("gradient") => return Err(Invalid),
        _ => return Err(Unsure),
    };
    let mut parts = solid(inner);
    let mut origin = None;
    if let [from, start, ..] = parts[..]
        && from.is_word("from")
    {
        origin = Some(colour(slice::from_ref(start), scene)?);
        parts.drain(..2);
    }
    let mut form = form(space);
    if name == "color" {
        if parts.is_empty() {
            return Err(Invalid);
        }
        form = match named(parts.remove(0)) {
            // In color() every channel goes from 0 to 1.
            Some(space) => Form {
                whole: [1.; 3],
                ..self::form(space)
            },
            None => return Err(Invalid),
        };
    }
    if origin.is_some_and(|origin| origin.lost(form.space)) {
        return Err(Unsure);
    }
    let origin = origin.map(|origin| origin.to(form.space));
    channels(&parts, form, origin)
}
fn channels(parts: &[&Part], form: Form, origin: Option<Colour>) -> Read<Colour> {
    let space = form.space;
    let hue = space.hue();
    // Only rgb() counts to 255.
    let scale = if space == Srgb { form.whole[0] } else { 1. };
    let mut names = Vec::new();
    if let Some(origin) = origin {
        let values = origin.plain().map(|value| value * scale);
        names.extend(form.names.into_iter().zip(values));
        names.push(("alpha", origin.alpha.unwrap_or_default()));
    }
    let comma = Part::Sign(',');
    let old = parts.contains(&&comma);
    let (written, alpha): (Vec<_>, _) = if old {
        if origin.is_some() || !matches!(space, Srgb | Hsl) {
            return Err(Invalid);
        }
        let args: Vec<_> = parts.split(|part| **part == comma).collect();
        match args[..] {
            [[a], [b], [c]] => (vec![*a, *b, *c], None),
            [[a], [b], [c], [alpha]] => (vec![*a, *b, *c], Some(*alpha)),
            _ => return Err(Invalid),
        }
    } else {
        match parts[..] {
            [a, b, c] => (vec![a, b, c], None),
            [a, b, c, Part::Sign('/'), alpha] => (vec![a, b, c], Some(alpha)),
            _ => return Err(Invalid),
        }
    };
    // A channel the origin has no value for is 0 in a sum and `none` alone.
    let missing = |part: &Part| {
        origin.is_some_and(|origin| {
            let values = origin.channels.into_iter().chain([origin.alpha]);
            let mut named = form.names.into_iter().chain(["alpha"]).zip(values);
            named.any(|(name, value)| value.is_none() && part.is_word(name))
        })
    };
    let read = |part: &Part| match part.is_word("none") || missing(part) {
        true if old => Err(Invalid),
        true => Ok(None),
        false => amount(part, &names).map(Some),
    };
    let mut channels = [None; 3];
    let mut kinds = [None; 3];
    for (i, part) in written.into_iter().enumerate() {
        let Some(Amount { value, kind }) = read(part)? else {
            continue;
        };
        kinds[i] = Some(kind);
        channels[i] = Some(match kind {
            Kind::Number | Kind::Angle if i == hue => value,
            Kind::Number if i != hue => value / scale,
            Kind::Percent if i != hue => value / 100. * form.whole[i] / scale,
            _ => return Err(Invalid),
        });
    }
    // With commas rgb() takes one kind throughout and hsl() percentages.
    let percent = |i: usize| kinds[i] == Some(Kind::Percent);
    if old && (percent(1) != percent(2) || percent(1) != (space == Hsl || percent(0))) {
        return Err(Invalid);
    }
    let bound = |i: usize, least: f64, most: f64, channels: &mut [Option<f64>; 3]| {
        channels[i] = channels[i].map(|value| value.max(least).min(most));
    };
    match space {
        Srgb if origin.is_none() => (0..3).for_each(|i| bound(i, 0., 1., &mut channels)),
        Hsl if origin.is_none() => (1..3).for_each(|i| bound(i, 0., 100., &mut channels)),
        Hwb => (1..3).for_each(|i| bound(i, 0., f64::INFINITY, &mut channels)),
        Lab | Lch | Oklab | Oklch => {
            bound(0, 0., form.whole[0], &mut channels);
            if hue == 2 {
                bound(1, 0., f64::INFINITY, &mut channels);
            }
        }
        _ => {}
    }
    let alpha = match alpha.map(read).transpose()? {
        None => origin.map_or(Some(1.), |origin| origin.alpha),
        Some(None) => None,
        Some(Some(Amount { value, kind })) => Some(match kind {
            Kind::Number => value.clamp(0., 1.),
            Kind::Percent => (value / 100.).clamp(0., 1.),
            _ => return Err(Invalid),
        }),
    };
    Ok(Colour {
        space,
        channels,
        alpha,
    })
}
/// `color-mix()` of two colours.
fn mix(inner: &[Part], scene: Scene) -> Read<Colour> {
    let mut groups: Vec<_> = commas(inner).map(solid).collect();
    let mut space = Oklab;
    let mut way = "shorter".to_owned();
    if let [first, how @ ..] = &groups[0][..]
        && first.is_word("in")
    {
        let (name, how) = how.split_first().ok_or(Invalid)?;
        space = match named(name) {
            Some(space) => space,
            None if name.is_word("hsl") => Hsl,
            None if name.is_word("hwb") => Hwb,
            None if name.is_word("lab") => Lab,
            None if name.is_word("lch") => Lch,
            None if name.is_word("oklab") => Oklab,
            None if name.is_word("oklch") => Oklch,
            None => return Err(Unsure),
        };
        match how {
            [] => {}
            [Part::Word(which), hue] if space.hue() < 3 && hue.is_word("hue") => {
                way = which.to_ascii_lowercase();
            }
            _ => return Err(Invalid),
        }
        groups.remove(0);
    }
    if !matches!(&*way, "shorter" | "longer" | "increasing" | "decreasing") {
        return Err(Invalid);
    }
    let [a, b] = &groups[..] else {
        return Err(Unsure);
    };
    let share = |part: &Part| match amount(part, &[])? {
        Amount {
            value,
            kind: Kind::Percent,
        } if (0. ..=100.).contains(&value) => Ok(Some(value)),
        _ => Err(Invalid),
    };
    let one = |group: &[&Part]| match group {
        [paint] => Ok((colour(slice::from_ref(*paint), scene)?, None)),
        [first, second] => {
            let percent = |part: &Part| match part {
                Part::Call(name, _) => is_math(name),
                part => matches!(part, Part::Percent(_)),
            };
            let (paint, part) = if percent(first) {
                (second, first)
            } else {
                (first, second)
            };
            Ok((colour(slice::from_ref(*paint), scene)?, share(part)?))
        }
        _ => Err(Invalid),
    };
    let ((a, p), (b, q)) = (one(a)?, one(b)?);
    let (p, q) = match (p, q) {
        (None, None) => (50., 50.),
        (Some(p), None) => (p, 100. - p),
        (None, Some(q)) => (100. - q, q),
        (Some(p), Some(q)) => (p, q),
    };
    let total = p + q;
    if total == 0. {
        return Err(Invalid);
    }
    if a.lost(space) || b.lost(space) {
        return Err(Unsure);
    }
    let (a, b, p, q) = (a.to(space), b.to(space), p / total, q / total);
    let joined = |a: Option<f64>, b: Option<f64>, join: &dyn Fn(f64, f64) -> f64| match (a, b) {
        (Some(a), Some(b)) => Some(join(a, b)),
        (one, other) => one.or(other),
    };
    let alpha = joined(a.alpha, b.alpha, &|a, b| a * p + b * q);
    let (over, under) = (a.alpha.or(b.alpha), b.alpha.or(a.alpha));
    let channels = std::array::from_fn(|i| {
        joined(a.channels[i], b.channels[i], &|x, y| {
            if i == space.hue() {
                return x + arc(x, y, &way) * q;
            }
            // Weighed by how much of each colour there is to see.
            match (over, under, alpha) {
                (Some(over), Some(under), Some(alpha)) if alpha > 0. => {
                    (x * over * p + y * under * q) / alpha
                }
                _ => x * p + y * q,
            }
        })
    });
    Ok(Colour {
        space,
        channels,
        alpha: alpha.map(|alpha| alpha * total.min(100.) / 100.),
    })
}
/// The way round the circle from one hue to another.
fn arc(from: f64, to: f64, way: &str) -> f64 {
    let turn = to.rem_euclid(360.) - from.rem_euclid(360.);
    match way {
        "increasing" if turn < 0. => turn + 360.,
        "decreasing" if turn > 0. => turn - 360.,
        "shorter" if turn > 180. => turn - 360.,
        "shorter" if turn < -180. => turn + 360.,
        "longer" if turn > 0. && turn < 180. => turn - 360.,
        "longer" if turn > -180. && turn <= 0. => turn + 360.,
        _ => turn,
    }
}

/// One layer of a background.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Image {
    None,
    Picture(Arc<str>),
    /// 0xrrggbbaa of its stops.
    Gradient {
        linear: bool,
        stops: Vec<u32>,
    },
    Other,
}
pub(super) fn images(parts: &[Part], scene: Scene) -> Read<Vec<Image>> {
    commas(parts)
        .map(|layer| match layer {
            [part] => image(part, scene).unwrap_or(Err(Invalid)),
            _ => Err(Invalid),
        })
        .collect()
}
/// The image a part stands for; None when it is something else.
fn image(part: &Part, scene: Scene) -> Option<Read<Image>> {
    let (name, inner) = match part {
        Part::Url(address) => return Some(Ok(Image::Picture(address.clone()))),
        Part::Call(name, inner) => (name, inner),
        _ if part.is_word("none") => return Some(Ok(Image::None)),
        _ => return None,
    };
    let stops = match name.strip_prefix("-webkit-").unwrap_or(name) {
        "linear-gradient" if !name.starts_with('-') => linear_stops(inner, scene),
        "gradient" if name.starts_with('-') => Ok(Vec::new()),
        "linear-gradient"
        | "radial-gradient"
        | "conic-gradient"
        | "repeating-linear-gradient"
        | "repeating-radial-gradient"
        | "repeating-conic-gradient" => loose_stops(inner, scene),
        "cross-fade" | "image" | "element" | "paint" => return Some(Ok(Image::Other)),
        _ => return None,
    };
    let linear = &**name == "linear-gradient";
    Some(stops.map(|stops| Image::Gradient { linear, stops }))
}
/// The colours of a gradient whose other parts are not looked at.
fn loose_stops(inner: &[Part], scene: Scene) -> Read<Vec<u32>> {
    let mut stops = Vec::new();
    for part in inner {
        match colour(slice::from_ref(part), scene) {
            Ok(found) => stops.push(found.packed()),
            Err(Unsure) => return Err(Unsure),
            Err(Invalid) => {}
        }
    }
    Ok(stops)
}
fn linear_stops(inner: &[Part], scene: Scene) -> Read<Vec<u32>> {
    let mut stops = Vec::new();
    // Whether the last group was a bare position, which only stands between
    // two colours.
    let mut hint = false;
    for (at, group) in commas(inner).enumerate() {
        let group = solid(group);
        let mut paint = None;
        let mut places = 0;
        for (i, part) in group.iter().enumerate() {
            match (amount(part, &[]), colour(slice::from_ref(*part), scene)) {
                (Ok(found), _) if found.is_length() => places += 1,
                // Either side of its positions, not between them.
                (_, Ok(found)) if paint.is_none() && (i == 0 || i + 1 == group.len()) => {
                    paint = Some(found);
                }
                (_, Err(Unsure)) => return Err(Unsure),
                _ if at == 0 && is_direction(&group) => break,
                _ => return Err(Invalid),
            }
        }
        match paint {
            Some(found) if places <= 2 => {
                stops.push(found.packed());
                hint = false;
            }
            None if at == 0 && is_direction(&group) => {}
            None if places == 1 && !hint && !stops.is_empty() => hint = true,
            _ => return Err(Invalid),
        }
    }
    if stops.is_empty() || hint {
        return Err(Invalid);
    }
    Ok(stops)
}
/// `45deg`, `to top left`, `in oklch` or two of them.
fn is_direction(group: &[&Part]) -> bool {
    let split = group.iter().position(|part| part.is_word("in"));
    let (way, space) = group.split_at(split.unwrap_or(group.len()));
    let side = |part: &&Part| {
        let sides = ["top", "bottom", "left", "right"];
        sides.iter().any(|word| part.is_word(word))
    };
    let way = match way {
        [] => !space.is_empty(),
        [one] => amount(one, &[]).is_ok_and(|a| a.kind == Kind::Angle || a.value == 0.),
        [to, sides @ ..] => to.is_word("to") && sides.len() <= 2 && sides.iter().all(side),
    };
    way && space.len() != 1 && space.iter().all(|part| matches!(part, Part::Word(_)))
}
/// The solid colour a gradient is taken for: the middle one of those that
/// can be seen. None when a picture lies among the layers.
pub(super) fn gradient(images: &[Image]) -> Option<u32> {
    let mut seen = Vec::new();
    for (at, image) in images.iter().enumerate() {
        match image {
            Image::Picture(_) => return None,
            Image::Gradient { linear, stops } if *linear || at > 0 => seen.extend(stops),
            _ if at == 0 => return None,
            _ => {}
        }
    }
    let seen: Vec<_> = seen.into_iter().filter(|stop| *stop & 255 >= 128).collect();
    seen.get(seen.len() / 2).copied()
}

/// The `background` shorthand.
pub(super) struct Background {
    /// None when it names no colour.
    pub colour: Option<Read<Colour>>,
    pub images: Vec<Image>,
}
pub(super) fn background(parts: &[Part], scene: Scene) -> Read<Background> {
    const WORDS: [&str; 19] = [
        "repeat",
        "repeat-x",
        "repeat-y",
        "no-repeat",
        "space",
        "round",
        "scroll",
        "fixed",
        "local",
        "border-box",
        "padding-box",
        "content-box",
        "text",
        "border-area",
        "left",
        "right",
        "top",
        "bottom",
        "center",
    ];
    let mut paint = None;
    let mut found = Vec::new();
    for layer in commas(parts) {
        // A colour is only the last layer's.
        if paint.is_some() || layer.is_empty() {
            return Err(Invalid);
        }
        let mut picture = None;
        let (mut places, mut sizes, mut sized) = (0, 0, false);
        for part in solid(layer) {
            if let Some(image) = image(part, scene)
                && picture.is_none()
            {
                picture = Some(image?);
                continue;
            }
            if *part == Part::Sign('/') && places > 0 && !sized {
                sized = true;
                continue;
            }
            let is = |words: &[&str]| words.iter().any(|word| part.is_word(word));
            if amount(part, &[]).is_ok_and(Amount::is_length)
                || sized && is(&["auto", "cover", "contain"])
            {
                if sized && sizes < 2 {
                    sizes += 1;
                } else {
                    places += 1;
                }
            } else if is(&WORDS[14..]) {
                places += 1;
            } else if !is(&WORDS) {
                match colour(slice::from_ref(part), scene) {
                    Err(Invalid) => return Err(Invalid),
                    _ if paint.is_some() => return Err(Invalid),
                    read => paint = Some(read),
                }
            }
        }
        if places > 4 || sized && sizes == 0 {
            return Err(Invalid);
        }
        found.push(picture.unwrap_or(Image::None));
    }
    Ok(Background {
        colour: paint,
        images: found,
    })
}

/// The first family of a `font-family` list.
pub(super) fn family(parts: &[Part]) -> Read<String> {
    let mut faces = commas(parts).map(|parts| face(parts).ok_or(Invalid));
    let first = faces.next().unwrap_or(Err(Invalid))?;
    faces.try_for_each(|face| face.map(drop))?;
    Ok(first)
}
/// A family's name, quoted or in words.
fn face(parts: &[Part]) -> Option<String> {
    if let [Part::Text(name)] = parts {
        return Some(name.trim().to_owned());
    }
    let words = solid(parts).into_iter().map(|part| match part {
        Part::Word(word) => Some(&**word),
        _ => None,
    });
    let words = words.collect::<Option<Vec<_>>>()?;
    (!words.is_empty()).then(|| words.join(" "))
}
/// The same of the `font` shorthand, where the families come after the size.
pub(super) fn font(parts: &[Part]) -> Read<String> {
    const SIZES: [&str; 10] = [
        "xx-small",
        "x-small",
        "small",
        "medium",
        "large",
        "x-large",
        "xx-large",
        "xxx-large",
        "smaller",
        "larger",
    ];
    let size = |part: &Part| {
        SIZES.iter().any(|word| part.is_word(word))
            || amount(part, &[]).is_ok_and(|a| a.is_length() && a.kind != Kind::Number)
    };
    let at = parts.iter().position(size).ok_or(Unsure)?;
    let mut rest = trim(&parts[at + 1..]);
    if let [Part::Sign('/'), after @ ..] = rest {
        // The line height is one part.
        rest = trim(trim(after).get(1..).ok_or(Invalid)?);
    }
    family(rest)
}
/// The typeface a variable names; None when it holds something else.
pub(super) fn typeface(parts: &[Part]) -> Option<String> {
    let first = commas(parts).next()?;
    face(first).filter(|name| !name.is_empty())
}
/// Whether a value is of a registered property's `syntax`. Invalid when that
/// is not a syntax, Unsure when it is one this does not judge.
pub(super) fn fits(syntax: &str, value: &[Part]) -> Read<bool> {
    let scene = Scene {
        dark: Some(true),
        current: Some(Colour::srgb([0.; 3], 1.)),
    };
    let judged = |read: Read<bool>| match read {
        Err(Invalid) => Ok(false),
        read => read,
    };
    let value = trim(value);
    let of = |kinds: &[Kind]| match value {
        [part] => judged(amount(part, &[]).map(|found| {
            kinds.contains(&found.kind)
                || kinds.contains(&Kind::Length) && found == Amount::number(0.)
        })),
        _ => Ok(false),
    };
    let mut answer = Ok(false);
    for one in syntax.split('|').map(str::trim) {
        let fit = match one {
            "*" if syntax.trim() == "*" => Ok(true),
            "<color>" => judged(colour(value, scene).map(|_| true)),
            "<number>" | "<integer>" => of(&[Kind::Number]),
            "<percentage>" => of(&[Kind::Percent]),
            "<length>" => of(&[Kind::Length]),
            "<length-percentage>" => of(&[Kind::Length, Kind::Percent, Kind::Both]),
            "<angle>" => of(&[Kind::Angle]),
            "<time>" => of(&[Kind::Time]),
            "<image>" => match value {
                [part] => judged(
                    image(part, scene)
                        .unwrap_or(Ok(Image::None))
                        .map(|image| image != Image::None),
                ),
                _ => Ok(false),
            },
            "<url>" => Ok(matches!(value, [Part::Url(_)])),
            "<string>" => Ok(matches!(value, [Part::Text(_)])),
            "<custom-ident>" => Ok(matches!(value, [Part::Word(_)])),
            "<resolution>" | "<transform-function>" | "<transform-list>" => Err(Unsure),
            _ if one.ends_with(['+', '#']) => Err(Unsure),
            _ if one.is_empty() || one.contains(['<', '*']) => return Err(Invalid),
            word => Ok(matches!(value, [part] if part.is_word(word))),
        };
        answer = match (answer, fit) {
            (Ok(true), _) | (_, Ok(true)) => Ok(true),
            (Err(flaw), _) | (_, Err(flaw)) => Err(flaw),
            _ => Ok(false),
        };
    }
    answer
}
