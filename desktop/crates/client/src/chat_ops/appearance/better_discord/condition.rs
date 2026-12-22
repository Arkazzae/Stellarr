//! What `@media` and `@supports` ask, answered for a 1280×800 window of the
//! newest Chromium, the one Discord's own app is made of.
use super::{
    paint::{self, Amount, Flaw, Kind, Scene, amount},
    select::Page,
    sheet::{Part, commas, solid, trim},
};

/// An answer, in the order that makes `and` the least and `or` the greatest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Tri {
    No,
    /// It is not known here what a browser would say.
    Unsure,
    Yes,
}
use Tri::{No, Unsure, Yes};
impl Tri {
    fn not(self) -> Self {
        match self {
            No => Yes,
            Unsure => Unsure,
            Yes => No,
        }
    }
}
impl From<bool> for Tri {
    fn from(yes: bool) -> Self {
        if yes { Yes } else { No }
    }
}

/// `not`, `and` and `or` over what `leaf` says of the tests between them.
/// None when the condition is malformed.
pub(super) fn condition<'p>(
    parts: &[&'p Part],
    leaf: &mut dyn FnMut(&'p Part) -> Option<Tri>,
) -> Option<Tri> {
    let mut one = |part: &'p Part| match part {
        Part::Round(inner) if is_condition(inner) => condition(&solid(inner), leaf),
        _ => leaf(part),
    };
    if let [not, part] = parts
        && not.is_word("not")
    {
        return one(part).map(Tri::not);
    }
    let (first, rest) = parts.split_first()?;
    let mut answer = one(first)?;
    let and = rest.first().is_some_and(|part| part.is_word("and"));
    for pair in rest.chunks(2) {
        let [word, part] = pair else {
            return None;
        };
        if !word.is_word(if and { "and" } else { "or" }) {
            return None;
        }
        let next = one(part)?;
        answer = if and {
            answer.min(next)
        } else {
            answer.max(next)
        };
    }
    Some(answer)
}
/// Whether a bracket holds tests of its own and not one feature.
pub(super) fn is_condition(inner: &[Part]) -> bool {
    match trim(inner).first() {
        Some(Part::Round(_)) => true,
        Some(Part::Call(name, _)) => matches!(&**name, "selector" | "style"),
        Some(part) => part.is_word("not"),
        None => false,
    }
}

pub(super) fn media(prelude: &[Part], light: bool) -> Tri {
    if trim(prelude).is_empty() {
        return Yes;
    }
    commas(prelude)
        .map(|query| self::query(&solid(query), light).unwrap_or(No))
        .max()
        .unwrap_or(No)
}
/// None when the query is malformed, which stands for no.
fn query(parts: &[&Part], light: bool) -> Option<Tri> {
    let mut test = |part: &Part| match part {
        Part::Round(inner) => feature(&solid(inner), light),
        _ => None,
    };
    let typed = |rest: &[&Part]| matches!(rest, [Part::Word(_), ..]);
    let (negated, rest) = match parts {
        [word, rest @ ..] if word.is_word("not") && typed(rest) => (true, rest),
        [word, rest @ ..] if word.is_word("only") && typed(rest) => (false, rest),
        _ => (false, parts),
    };
    let (kind, more) = match rest {
        [kind @ Part::Word(_), more @ ..] if !kind.is_word("not") => (kind, more),
        _ => return condition(rest, &mut test),
    };
    let more = match more {
        [] => Yes,
        // Only `and` may follow a type.
        [and, more @ ..] if and.is_word("and") && !more.iter().any(|part| part.is_word("or")) => {
            condition(more, &mut test)?
        }
        _ => return None,
    };
    let screen = kind.is_word("screen") || kind.is_word("all");
    let answer = more.min(screen.into());
    Some(if negated { answer.not() } else { answer })
}
fn measure(name: &str) -> Option<(f64, Kind)> {
    Some(match name {
        "width" => (1280., Kind::Length),
        "height" => (800., Kind::Length),
        "aspect-ratio" => (1.6, Kind::Number),
        "resolution" => (1., Kind::Resolution),
        "-webkit-device-pixel-ratio" | "-webkit-transform-3d" => (1., Kind::Number),
        "color" => (8., Kind::Number),
        "color-index" | "monochrome" | "grid" => (0., Kind::Number),
        _ => return None,
    })
}
fn setting(name: &str, light: bool) -> Option<&'static str> {
    Some(match name {
        "orientation" => "landscape",
        "prefers-color-scheme" if light => "light",
        "prefers-color-scheme" => "dark",
        "prefers-reduced-motion" | "prefers-contrast" | "prefers-reduced-transparency" => {
            "no-preference"
        }
        "hover" | "any-hover" => "hover",
        "pointer" | "any-pointer" => "fine",
        "forced-colors" | "inverted-colors" => "none",
        "update" => "fast",
        "display-mode" => "browser",
        "overflow-block" | "overflow-inline" => "scroll",
        _ => return None,
    })
}
/// The value a feature is held against, not a number when it is not worked
/// out.
fn size(parts: &[&Part], kind: Kind) -> Option<f64> {
    let one = |part: &Part, kind| match amount(part, &[]) {
        Ok(found) if found.kind == kind => Some(found.value),
        Ok(Amount { value: 0., .. }) if kind == Kind::Length => Some(0.),
        Err(Flaw::Unsure) => Some(f64::NAN),
        _ => None,
    };
    match parts {
        [part] => one(part, kind),
        [a, Part::Sign('/'), b] if kind == Kind::Number => Some(one(a, kind)? / one(b, kind)?),
        _ => None,
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Order {
    Less,
    AtMost,
    Equal,
    AtLeast,
    More,
}
impl Order {
    fn holds(self, a: f64, b: f64) -> Tri {
        if a.is_nan() || b.is_nan() {
            return Unsure;
        }
        Tri::from(match self {
            Self::Less => a < b,
            Self::AtMost => a <= b,
            Self::Equal => (a - b).abs() < 1e-6,
            Self::AtLeast => a >= b,
            Self::More => a > b,
        })
    }
}
fn feature(parts: &[&Part], light: bool) -> Option<Tri> {
    let (sides, orders) = compared(parts);
    let name = |side: &[&Part]| match side {
        [Part::Word(name)] => Some(name.to_ascii_lowercase()),
        _ => None,
    };
    match (&sides[..], &orders[..]) {
        ([side], []) => match side.split_first()? {
            (Part::Word(name), rest) => plain(&name.to_ascii_lowercase(), rest, light),
            _ => None,
        },
        ([a, b], [order]) => match (name(a), name(b)) {
            (Some(name), _) => held(&name, |value, kind| {
                Some(order.holds(value, size(b, kind)?))
            }),
            (_, Some(name)) => held(&name, |value, kind| {
                Some(order.holds(size(a, kind)?, value))
            }),
            _ => None,
        },
        ([a, middle, b], [first, second]) => held(&name(middle)?, |value, kind| {
            let below = first.holds(size(a, kind)?, value);
            Some(below.min(second.holds(value, size(b, kind)?)))
        }),
        _ => None,
    }
}
fn held(name: &str, test: impl FnOnce(f64, Kind) -> Option<Tri>) -> Option<Tri> {
    match measure(name) {
        Some((value, kind)) => test(value, kind),
        None if foreign(name) => None,
        None => Some(Unsure),
    }
}
/// The parts between `<`, `>`, `=` and the two they make with `=`.
fn compared<'a>(parts: &[&'a Part]) -> (Vec<Vec<&'a Part>>, Vec<Order>) {
    let mut sides = vec![Vec::new()];
    let mut orders = Vec::new();
    let mut parts = parts.iter().peekable();
    while let Some(&part) = parts.next() {
        let mut equal = || parts.next_if(|next| ***next == Part::Sign('=')).is_some();
        orders.push(match part {
            Part::Sign('<') if equal() => Order::AtMost,
            Part::Sign('<') => Order::Less,
            Part::Sign('>') if equal() => Order::AtLeast,
            Part::Sign('>') => Order::More,
            Part::Sign('=') => Order::Equal,
            _ => {
                if let Some(side) = sides.last_mut() {
                    side.push(part);
                }
                continue;
            }
        });
        sides.push(Vec::new());
    }
    (sides, orders)
}
/// `(name)` and `(name: value)`.
fn plain(name: &str, rest: &[&Part], light: bool) -> Option<Tri> {
    let value = match rest {
        [] => None,
        [Part::Sign(':'), value @ ..] => Some(value),
        _ => return None,
    };
    if let Some(set) = setting(name, light) {
        return Some(match value {
            None => (!matches!(set, "none" | "no-preference")).into(),
            Some([value @ Part::Word(_)]) => value.is_word(set).into(),
            Some(_) => return None,
        });
    }
    let (order, bare) = if name.contains("min-") {
        (Order::AtLeast, name.replacen("min-", "", 1))
    } else if name.contains("max-") {
        (Order::AtMost, name.replacen("max-", "", 1))
    } else {
        (Order::Equal, name.to_owned())
    };
    held(&bare, |have, kind| match value {
        None => Some((have != 0.).into()),
        Some(value) => Some(order.holds(have, size(value, kind)?)),
    })
}

/// Properties Chromium knows that themes ask about, whatever their value.
const KNOWN: [&str; 26] = [
    "-webkit-app-region",
    "-webkit-appearance",
    "-webkit-backdrop-filter",
    "-webkit-background-clip",
    "-webkit-line-clamp",
    "-webkit-mask",
    "-webkit-mask-image",
    "-webkit-text-fill-color",
    "-webkit-text-stroke",
    "anchor-name",
    "appearance",
    "aspect-ratio",
    "backdrop-filter",
    "clip-path",
    "content",
    "corner-shape",
    "display",
    "filter",
    "gap",
    "grid-template-columns",
    "mask",
    "mask-image",
    "position",
    "scrollbar-color",
    "scrollbar-width",
    "white-space-collapse",
];
pub(super) fn supports(prelude: &[Part], page: &Page) -> Tri {
    condition(&solid(prelude), &mut |part| match part {
        Part::Round(inner) => Some(declaration(inner).unwrap_or(Unsure)),
        Part::Call(name, inner) if &**name == "selector" => {
            Some(page.select(inner, None).is_some().into())
        }
        Part::Call(..) => Some(Unsure),
        _ => None,
    })
    .unwrap_or(No)
}
fn declaration(inner: &[Part]) -> Option<Tri> {
    let (Part::Word(name), rest) = trim(inner).split_first()? else {
        return None;
    };
    let [Part::Sign(':'), value @ ..] = trim(rest) else {
        return None;
    };
    let name = name.to_ascii_lowercase();
    if foreign(&name) || value.iter().any(is_foreign) {
        return Some(No);
    }
    let scene = Scene {
        dark: Some(true),
        current: Some(paint::Colour::srgb([0.; 3], 1.)),
    };
    let flaw = match &*name {
        "color" | "background-color" => paint::colour(value, scene).err(),
        "background-image" => paint::images(value, scene).err(),
        "background" => paint::background(value, scene).err(),
        name if name.starts_with("--") || KNOWN.contains(&name) => None,
        _ => Some(Flaw::Unsure),
    };
    Some(match flaw {
        None => Yes,
        Some(Flaw::Invalid) => No,
        Some(Flaw::Unsure) => Unsure,
    })
}
/// Whether a name is another browser's own.
fn foreign(name: &str) -> bool {
    ["-moz-", "-ms-", "-o-"]
        .iter()
        .any(|start| name.starts_with(start))
}
fn is_foreign(part: &Part) -> bool {
    match part {
        Part::Word(name) => foreign(name),
        Part::Call(name, inner) => foreign(name) || inner.iter().any(is_foreign),
        _ => false,
    }
}
