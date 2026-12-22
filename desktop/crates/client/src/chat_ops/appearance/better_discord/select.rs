//! Which elements of Discord a selector means. The page is the skeleton that
//! lib/betterDiscord/evaluate.ts puts a theme's sheet over: Discord's root
//! elements under the class names it has used for them. A selector becomes
//! the set of them it matches as it is read.
use super::sheet::{Part, commas, solid, trim};

/// The themes of Discord a sheet can be written for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Variant {
    Dark,
    Darker,
    Midnight,
    Light,
}
impl Variant {
    pub fn class(self) -> &'static str {
        match self {
            Self::Dark => "theme-dark",
            Self::Darker => "theme-darker",
            Self::Midnight => "theme-midnight",
            Self::Light => "theme-light",
        }
    }
}

/// A bit for every element of the page.
type Set = u32;
pub(super) type Weight = [u32; 3];

pub(super) const ROOT: usize = 0;
pub(super) const BODY: usize = 5;
pub(super) const MOUNT: usize = 6;
pub(super) const APP: usize = 7;
pub(super) const FRAME: usize = 8;
pub(super) const PARENT: usize = 10;
pub(super) const PROBE: usize = 11;
pub(super) const GUILDS: usize = 12;
pub(super) const SIDEBAR: usize = 13;
pub(super) const CHANNELS: usize = 14;
pub(super) const CHAT: usize = 15;
pub(super) const CONTENT: usize = 17;
pub(super) const MESSAGE: usize = 18;
pub(super) const INPUT: usize = 20;
/// Tag, id, classes and parent. The root and the body get their classes from
/// the variant.
const SKELETON: [(&str, &str, &str, usize); 21] = [
    ("html", "", "", ROOT),
    ("head", "", "", ROOT),
    ("meta", "", "", 1),
    ("style", "canary", "", 1),
    ("style", "theme", "", 1),
    ("body", "", "", ROOT),
    (
        "div",
        "app-mount",
        "appMount__51fd7 appMount_gEkNtR appMount_ea7e65",
        BODY,
    ),
    (
        "div",
        "stellarr-app",
        "app__160d8 app_a01fb1 app_YRXZu0 app_QbT-Jy app-2CXKsg visual-refresh",
        MOUNT,
    ),
    (
        "div",
        "stellarr-frame",
        "bg__960e4 bg_d4b6c5 bg_Fd0FEH",
        APP,
    ),
    ("div", "", "layers__960e4 layers_d4b6c5", APP),
    ("div", "stellarr-parent", "", 9),
    ("div", "stellarr-probe", "", PARENT),
    (
        "nav",
        "stellarr-guilds",
        "guilds_c48ade guilds_pog62O guilds__2b93a guilds-2JjMmN wrapper-1Rf91z",
        PARENT,
    ),
    (
        "div",
        "stellarr-sidebar",
        "sidebar_c48ade sidebar_a4d4d9 sidebar-1tnWFu sidebar_pog62O sidebar_cR4ic2",
        PARENT,
    ),
    (
        "div",
        "stellarr-channel-list",
        "container__2637a container_H5ozaj channels-Ie2l6A",
        SIDEBAR,
    ),
    (
        "div",
        "stellarr-chat",
        "chat_f75fb0 chat_a7d72e chat-2ZfjoI chat_z_gUBg",
        PARENT,
    ),
    ("div", "", "content_f75fb0", CHAT),
    (
        "main",
        "stellarr-chat-content",
        "chatContent_f75fb0 chatContent_a7d72e chatContent_z_gUBg chatContent-3KubbW",
        16,
    ),
    (
        "div",
        "stellarr-message",
        "messageContent_c19a55 markup__75297 markup-eYLPri messageContent-2t3eCI",
        CONTENT,
    ),
    (
        "div",
        "",
        "channelTextArea_f75fb0 channelTextArea__74017 channelTextArea_z_gUBg inner-zqa7da",
        CHAT,
    ),
    (
        "div",
        "stellarr-input",
        "themedBackground__74017 themedBackground_2x8-Qn scrollableContainer__74017 scrollableContainer-15eg7h",
        19,
    ),
];

/// An element, its `::before` or its `::after`.
pub(super) type Place = usize;
pub(super) fn before(element: usize) -> Place {
    element * 3 + 1
}
pub(super) fn after(element: usize) -> Place {
    element * 3 + 2
}
pub(super) fn itself(element: usize) -> Place {
    element * 3
}
/// What a place inherits from.
pub(super) fn above(place: Place) -> Option<Place> {
    match (place / 3, place % 3) {
        (ROOT, 0) => None,
        (element, 0) => Some(itself(SKELETON[element].3)),
        (element, _) => Some(itself(element)),
    }
}

pub(super) struct Page {
    root: String,
}
/// The elements a rule is for, as `&` in the rules inside it.
#[derive(Clone, Copy, Debug)]
pub(super) struct Outer {
    set: Set,
    weight: Weight,
}
#[derive(Debug)]
pub(super) struct Selected {
    pub hits: Vec<(Place, Weight)>,
    pub outer: Outer,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Link {
    Within,
    Child,
    Next,
    Later,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Own = 0,
    Before = 1,
    After = 2,
    /// Another pseudo-element, which nothing here reads.
    Elsewhere = 3,
}
struct Chain {
    /// The link the selector begins with, as in `> a`.
    lead: Option<Link>,
    first: Set,
    rest: Vec<(Link, Set)>,
    weight: Weight,
    side: Side,
}

fn elements(set: Set) -> impl Iterator<Item = usize> {
    (0..SKELETON.len()).filter(move |at| set >> at & 1 == 1)
}
fn those(test: impl Fn(usize) -> bool) -> Set {
    (0..SKELETON.len())
        .filter(|&at| test(at))
        .fold(0, |set, at| set | 1 << at)
}
fn all() -> Set {
    those(|_| true)
}
fn add(a: Weight, b: Weight) -> Weight {
    std::array::from_fn(|i| a[i].saturating_add(b[i]))
}
fn siblings(at: usize) -> Vec<usize> {
    if at == ROOT {
        return vec![ROOT];
    }
    (1..SKELETON.len())
        .filter(|&other| SKELETON[other].3 == SKELETON[at].3)
        .collect()
}
fn step(set: Set, link: Link) -> Set {
    let inside = |at: usize| at != ROOT && set >> SKELETON[at].3 & 1 == 1;
    match link {
        Link::Child => those(inside),
        Link::Within => {
            // A parent always stands before its children.
            (1..SKELETON.len()).fold(0, |found: Set, at| {
                let within = inside(at) || found >> SKELETON[at].3 & 1 == 1;
                found | Set::from(within) << at
            })
        }
        Link::Next | Link::Later => those(|at| {
            let row = siblings(at);
            let mut earlier = row.iter().rev().skip_while(|&&other| other >= at);
            if link == Link::Next {
                earlier.next().is_some_and(|other| set >> other & 1 == 1)
            } else {
                earlier.any(|other| set >> other & 1 == 1)
            }
        }),
    }
}
fn follow(first: Set, rest: &[(Link, Set)]) -> Set {
    rest.iter()
        .fold(first, |set, &(link, next)| step(set, link) & next)
}
/// The link at the start of `parts`, and what comes after it.
fn link(parts: &[Part]) -> (Option<Link>, &[Part]) {
    let rest = trim(parts);
    let found = match rest.first() {
        Some(Part::Sign('>')) => Link::Child,
        Some(Part::Sign('+')) => Link::Next,
        Some(Part::Sign('~')) => Link::Later,
        _ => return ((rest.len() < parts.len()).then_some(Link::Within), rest),
    };
    (Some(found), trim(&rest[1..]))
}
fn has_outer(parts: &[Part]) -> bool {
    parts
        .iter()
        .any(|part| *part == Part::Sign('&') || part.inner().is_some_and(has_outer))
}

/// States nothing on the page is in, and kinds of element it has none of.
const NEVER: [&str; 46] = [
    "-webkit-any-link",
    "-webkit-autofill",
    "-webkit-drag",
    "-webkit-full-screen",
    "active",
    "any-link",
    "autofill",
    "checked",
    "corner-present",
    "decrement",
    "default",
    "disabled",
    "double-button",
    "enabled",
    "end",
    "focus",
    "focus-visible",
    "focus-within",
    "fullscreen",
    "horizontal",
    "host",
    "hover",
    "in-range",
    "increment",
    "indeterminate",
    "invalid",
    "link",
    "modal",
    "no-button",
    "open",
    "optional",
    "out-of-range",
    "picture-in-picture",
    "placeholder-shown",
    "popover-open",
    "read-write",
    "required",
    "single-button",
    "start",
    "target",
    "user-invalid",
    "user-valid",
    "valid",
    "vertical",
    "visited",
    "window-inactive",
];
/// Pseudo-elements besides `::before`, `::after` and the `-webkit-` ones.
const ASIDE: [&str; 16] = [
    "backdrop",
    "checkmark",
    "cue",
    "details-content",
    "file-selector-button",
    "first-letter",
    "first-line",
    "grammar-error",
    "highlight",
    "marker",
    "part",
    "picker-icon",
    "placeholder",
    "selection",
    "slotted",
    "spelling-error",
];

impl Page {
    pub fn new(variant: Variant) -> Self {
        let theme = match variant {
            Variant::Darker | Variant::Midnight => "theme-dark ",
            Variant::Dark | Variant::Light => "",
        };
        Self {
            root: format!(
                "{theme}{} visual-refresh platform-web full-motion",
                variant.class()
            ),
        }
    }
    fn classes(&self, at: usize) -> &str {
        match at {
            ROOT => &self.root,
            BODY => self.root.split(" visual-").next().unwrap_or_default(),
            _ => SKELETON[at].2,
        }
    }
    /// What a rule's selectors match, or None when one of them is not a
    /// selector, which spoils the whole rule. `outer` is the rule this one
    /// stands in.
    pub fn select(&self, prelude: &[Part], outer: Option<Outer>) -> Option<Selected> {
        let reader = Reader { page: self, outer };
        let mut hits: Vec<(Place, Weight)> = Vec::new();
        let mut set = 0;
        let mut heaviest = [0; 3];
        for parts in commas(prelude) {
            let mut chain = reader.chain(parts)?;
            let found = match (outer, chain.lead) {
                (None, Some(_)) => return None,
                (Some(outer), lead) if lead.is_some() || !has_outer(parts) => {
                    chain.weight = add(chain.weight, outer.weight);
                    let first = step(outer.set, lead.unwrap_or(Link::Within)) & chain.first;
                    follow(first, &chain.rest)
                }
                _ => follow(chain.first, &chain.rest),
            };
            heaviest = heaviest.max(chain.weight);
            if chain.side == Side::Own {
                set |= found;
            }
            if chain.side == Side::Elsewhere {
                continue;
            }
            for at in elements(found) {
                let place = itself(at) + chain.side as usize;
                match hits.iter_mut().find(|(other, _)| *other == place) {
                    Some((_, weight)) => *weight = chain.weight.max(*weight),
                    None => hits.push((place, chain.weight)),
                }
            }
        }
        Some(Selected {
            hits,
            outer: Outer {
                set,
                weight: heaviest,
            },
        })
    }
}

/// A simple selector's set and weight, and what comes after it.
type Simple<'p> = (Set, Weight, &'p [Part]);
const TYPE: Weight = [0, 0, 1];
const CLASS: Weight = [0, 1, 0];
const ID: Weight = [1, 0, 0];

struct Reader<'a> {
    page: &'a Page,
    outer: Option<Outer>,
}
impl Reader<'_> {
    fn chain(&self, parts: &[Part]) -> Option<Chain> {
        let (lead, rest) = link(trim(parts));
        let (first, weight, side, mut rest) = self.compound(rest)?;
        let mut chain = Chain {
            lead,
            first,
            rest: Vec::new(),
            weight,
            side,
        };
        while !rest.is_empty() {
            let (link, after) = link(rest);
            // Nothing stands inside a pseudo-element.
            if chain.side != Side::Own {
                return None;
            }
            let (set, weight, side, after) = self.compound(after)?;
            chain.rest.push((link?, set));
            chain.weight = add(chain.weight, weight);
            chain.side = side;
            rest = after;
        }
        Some(chain)
    }
    fn compound<'p>(&self, parts: &'p [Part]) -> Option<(Set, Weight, Side, &'p [Part])> {
        let mut rest = parts;
        let (mut set, mut weight, mut side) = (all(), [0; 3], Side::Own);
        let ends = |part: &Part| matches!(part, Part::Space | Part::Sign('>' | '+' | '~'));
        while rest.first().is_some_and(|part| !ends(part)) {
            if let Some((found, after)) = pseudo_element(rest) {
                if side != Side::Own {
                    side = Side::Elsewhere;
                } else {
                    side = found?;
                }
                weight = add(weight, TYPE);
                rest = after;
                continue;
            }
            // Only states may follow a pseudo-element.
            if side != Side::Own && rest[0] != Part::Sign(':') {
                return None;
            }
            let (found, heavier, after) = match rest {
                [Part::Word(tag), after @ ..] if rest.len() == parts.len() => {
                    let set = those(|at| tag.eq_ignore_ascii_case(SKELETON[at].0));
                    (set, TYPE, after)
                }
                [Part::Sign('*'), after @ ..] if rest.len() == parts.len() => {
                    (all(), [0; 3], after)
                }
                _ => self.simple(rest)?,
            };
            set &= found;
            weight = add(weight, heavier);
            rest = after;
        }
        (rest.len() < parts.len()).then_some((set, weight, side, rest))
    }
    fn simple<'p>(&self, parts: &'p [Part]) -> Option<Simple<'p>> {
        match parts {
            [Part::Sign('&'), rest @ ..] => {
                let (set, weight) = self
                    .outer
                    .map_or((1 << ROOT, [0; 3]), |o| (o.set, o.weight));
                Some((set, weight, rest))
            }
            [Part::Hash(id, true), rest @ ..] => {
                Some((those(|at| SKELETON[at].1 == &**id), ID, rest))
            }
            [Part::Sign('.'), Part::Word(class), rest @ ..] => {
                let of = |at| {
                    self.page
                        .classes(at)
                        .split(' ')
                        .any(|name| name == &**class)
                };
                Some((those(of), CLASS, rest))
            }
            [Part::Square(inner), rest @ ..] => Some((self.attribute(inner)?, CLASS, rest)),
            [Part::Sign(':'), Part::Word(name), rest @ ..] => {
                Some((state(&name.to_ascii_lowercase())?, CLASS, rest))
            }
            [Part::Sign(':'), Part::Call(name, inner), rest @ ..] => {
                let (set, weight) = self.function(name, inner)?;
                Some((set, weight, rest))
            }
            _ => None,
        }
    }
    fn attribute(&self, inner: &[Part]) -> Option<Set> {
        let parts = solid(inner);
        let (Part::Word(name), test) = parts.split_first()? else {
            return None;
        };
        let value = |at: usize| {
            let value = match &*name.to_ascii_lowercase() {
                "class" => self.page.classes(at),
                "id" => SKELETON[at].1,
                _ => "",
            };
            (!value.is_empty()).then_some(value)
        };
        let (how, test) = match test {
            [] => return Some(those(|at| value(at).is_some())),
            [Part::Sign('='), test @ ..] => ('=', test),
            [Part::Sign(how), Part::Sign('='), test @ ..] => (*how, test),
            _ => return None,
        };
        let (Part::Word(want) | Part::Text(want), flag) = test.split_first()? else {
            return None;
        };
        let loose = match flag {
            [] => false,
            [flag] if flag.is_word("s") => false,
            [flag] if flag.is_word("i") => true,
            _ => return None,
        };
        let cased = |text: &str| {
            if loose {
                text.to_ascii_lowercase()
            } else {
                text.to_owned()
            }
        };
        let want = cased(want);
        let empty = want.is_empty();
        let test: fn(&str, &str) -> bool = match how {
            '=' => |have, want| have == want,
            '~' => |have, want| have.split(' ').any(|word| word == want),
            '|' => |have, want| {
                have.strip_prefix(want)
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('-'))
            },
            '^' => |have, want| have.starts_with(want),
            '$' => |have, want| have.ends_with(want),
            '*' => |have, want| have.contains(want),
            _ => return None,
        };
        Some(those(|at| {
            value(at).is_some_and(|have| !empty && test(&cased(have), &want))
        }))
    }
    fn function(&self, name: &str, inner: &[Part]) -> Option<(Set, Weight)> {
        match name {
            "is" | "-webkit-any" => self.list(inner, true),
            "where" => Some((self.list(inner, true)?.0, [0; 3])),
            "not" => {
                let (set, weight) = self.list(inner, false)?;
                Some((!set & all(), weight))
            }
            "has" => {
                let mut heaviest = [0; 3];
                let mut set = 0;
                for parts in commas(inner) {
                    let chain = self.chain(parts)?;
                    if chain.side != Side::Own {
                        return None;
                    }
                    let lead = chain.lead.unwrap_or(Link::Within);
                    set |= those(|at| follow(step(1 << at, lead) & chain.first, &chain.rest) != 0);
                    heaviest = heaviest.max(chain.weight);
                }
                Some((set, heaviest))
            }
            "nth-child" | "nth-last-child" => {
                let of = inner.iter().position(|part| part.is_word("of"));
                let (of, weight) = match of {
                    Some(at) => self.list(&inner[at + 1..], false)?,
                    None => (all(), [0; 3]),
                };
                let until = inner.iter().position(|part| part.is_word("of"));
                let steps = steps(&inner[..until.unwrap_or(inner.len())])?;
                let last = name == "nth-last-child";
                let set = of & nth(steps, last, |_, other| of >> other & 1 == 1);
                Some((set, add(weight, CLASS)))
            }
            "nth-of-type" | "nth-last-of-type" => {
                let last = name == "nth-last-of-type";
                Some((nth(steps(inner)?, last, same_type), CLASS))
            }
            "dir" => match solid(inner)[..] {
                [way @ Part::Word(_)] => Some((if way.is_word("ltr") { all() } else { 0 }, CLASS)),
                _ => None,
            },
            // No element of the page names its language.
            "lang" | "host" | "host-context" | "state" => Some((0, CLASS)),
            _ => None,
        }
    }
    /// The union of a list and the weight of the heaviest in it. A forgiving
    /// list only loses the selectors that are not ones.
    fn list(&self, parts: &[Part], forgiving: bool) -> Option<(Set, Weight)> {
        let mut found = (0, [0; 3]);
        for parts in commas(parts) {
            let chain = self
                .chain(parts)
                .filter(|chain| chain.lead.is_none() && chain.side == Side::Own);
            match chain {
                Some(chain) => {
                    found.0 |= follow(chain.first, &chain.rest);
                    found.1 = found.1.max(chain.weight);
                }
                None if forgiving => {}
                None => return None,
            }
        }
        Some(found)
    }
}
/// The pseudo-element at the start of `parts`: None inside when there is no
/// such one.
fn pseudo_element(parts: &[Part]) -> Option<(Option<Side>, &[Part])> {
    let [Part::Sign(':'), rest @ ..] = parts else {
        return None;
    };
    let (double, rest) = match rest {
        [Part::Sign(':'), rest @ ..] => (true, rest),
        _ => (false, rest),
    };
    let (Part::Word(name) | Part::Call(name, _), after) = rest.split_first()? else {
        return double.then_some((None, rest));
    };
    let name = name.to_ascii_lowercase();
    let side = match &*name {
        "before" => Side::Before,
        "after" => Side::After,
        "first-line" | "first-letter" => Side::Elsewhere,
        _ if !double => return None,
        name if name.starts_with("-webkit-")
            || name.starts_with("view-transition")
            || name.starts_with("scroll-")
            || ASIDE.contains(&name) =>
        {
            Side::Elsewhere
        }
        _ => return Some((None, after)),
    };
    Some((Some(side), after))
}
fn same_type(at: usize, other: usize) -> bool {
    SKELETON[at].0 == SKELETON[other].0
}
fn state(name: &str) -> Option<Set> {
    let any = |_, _| true;
    let first = |last, same: fn(usize, usize) -> bool| nth((0, 1), last, same);
    Some(match name {
        "root" | "scope" => 1 << ROOT,
        "first-child" => first(false, any),
        "last-child" => first(true, any),
        "only-child" => first(false, any) & first(true, any),
        "first-of-type" => first(false, same_type),
        "last-of-type" => first(true, same_type),
        "only-of-type" => first(false, same_type) & first(true, same_type),
        "empty" => those(|at| (1..SKELETON.len()).all(|other| SKELETON[other].3 != at)),
        "defined" | "read-only" => all(),
        _ if NEVER.contains(&name) => 0,
        _ => return None,
    })
}
/// The elements that are number `a·n + b` among the siblings `counted` with
/// them.
fn nth((a, b): (i64, i64), last: bool, counted: impl Fn(usize, usize) -> bool) -> Set {
    those(|at| {
        let row = siblings(at).into_iter().filter(|&other| counted(at, other));
        let place = 1 + row
            .filter(|&other| if last { other > at } else { other < at })
            .count() as i64;
        match a {
            0 => place == b,
            _ => (place - b) % a == 0 && (place - b) / a >= 0,
        }
    })
}
/// `a·n + b`.
fn steps(parts: &[Part]) -> Option<(i64, i64)> {
    let mut parts = solid(parts);
    if parts.first() == Some(&&Part::Sign('+')) {
        parts.remove(0);
    }
    let (first, rest) = parts.split_first()?;
    let whole = |n: f64| (n.fract() == 0. && n.abs() < 1e9).then_some(n as i64);
    let (a, unit) = match first {
        Part::Number(b) if rest.is_empty() => return Some((0, whole(*b)?)),
        Part::Word(word) if rest.is_empty() && word.eq_ignore_ascii_case("even") => {
            return Some((2, 0));
        }
        Part::Word(word) if rest.is_empty() && word.eq_ignore_ascii_case("odd") => {
            return Some((2, 1));
        }
        Part::Unit(a, unit) => (whole(*a)?, unit.to_string()),
        Part::Word(word) => match word.to_ascii_lowercase().strip_prefix('-') {
            Some(unit) => (-1, unit.to_owned()),
            None => (1, word.to_ascii_lowercase()),
        },
        _ => return None,
    };
    let b = match (unit.strip_prefix('n')?, rest) {
        ("", []) => 0,
        ("", [Part::Number(b)] | [Part::Sign('+'), Part::Number(b)]) => whole(*b)?,
        ("" | "-", [Part::Sign('-'), Part::Number(b)]) | ("-", [Part::Number(b)]) => -whole(*b)?,
        (b, []) => b.parse::<i32>().ok()?.into(),
        _ => return None,
    };
    Some((a, b))
}
