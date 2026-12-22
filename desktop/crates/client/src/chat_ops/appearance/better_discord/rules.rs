//! A sheet's rules as a browser takes them apart: which declarations stand
//! for which elements, under what conditions, in which layer. Only what the
//! cascade reads is kept: custom properties and a few that paint.
use super::{
    condition::{Tri, media, supports},
    paint,
    select::{Outer, Page, Place, Weight},
    sheet::{Part, commas, trim},
};
use std::{cmp::Reverse, collections::HashMap, rc::Rc};

/// The properties the cascade reads besides the custom ones.
const PLAIN: [&str; 12] = [
    "all",
    "background",
    "background-color",
    "background-image",
    "color",
    "color-scheme",
    "container",
    "container-name",
    "container-type",
    "content",
    "font",
    "font-family",
];

/// What a rule stands under that cannot be settled for the page as a whole.
#[derive(Clone, Copy)]
pub(super) enum Guard<'a> {
    Container(&'a [Part]),
    /// Something this reader does not know the answer to.
    Unsure,
}
#[derive(Clone, Copy)]
pub(super) struct Claim<'a> {
    pub name: &'a str,
    pub value: &'a [Part],
    important: bool,
    order: usize,
    rule: usize,
}
struct Rule {
    hits: Rc<Vec<(Place, Weight)>>,
    guard: Option<usize>,
    layer: usize,
}
/// What `@property` says of a custom property.
#[derive(Clone, Copy)]
pub(super) struct Registered<'a> {
    pub syntax: &'a str,
    pub inherits: bool,
    pub initial: Option<&'a [Part]>,
}
pub(super) struct Rules<'a> {
    rules: Vec<Rule>,
    /// By the property's name, in the order they stand.
    claims: HashMap<&'a str, Vec<Claim<'a>>>,
    /// Each with the one around it.
    pub guards: Vec<(Guard<'a>, Option<usize>)>,
    pub registered: HashMap<&'a str, Registered<'a>>,
    /// The layers inside each layer. The first holds what is in none.
    layers: Vec<Vec<usize>>,
    named: HashMap<(usize, &'a str), usize>,
    /// Where each layer stands among all, the strongest last.
    ranks: Vec<usize>,
}
/// Where a rule stands.
#[derive(Clone)]
struct Spot {
    /// The style rule around it.
    outer: Option<Outer>,
    hits: Rc<Vec<(Place, Weight)>>,
    guard: Option<usize>,
    layer: usize,
}

fn ends(part: &Part) -> bool {
    matches!(part, Part::Curly(_) | Part::Sign(';')) || part.is_import()
}
fn ahead(mut parts: &[Part]) -> &[Part] {
    while let [Part::Space, rest @ ..] = parts {
        parts = rest;
    }
    parts
}
/// The `name: value` at the start of a block's contents, and what comes
/// after it.
fn declaration(parts: &[Part]) -> Option<(&str, &[Part], &[Part])> {
    let (Part::Word(name), rest) = parts.split_first()? else {
        return None;
    };
    let [Part::Sign(':'), rest @ ..] = ahead(rest) else {
        return None;
    };
    // `a:hover { … }` is a rule.
    let block = |part: &Part| matches!(part, Part::Curly(_)) && !name.starts_with("--");
    let end = rest
        .iter()
        .position(|part| *part == Part::Sign(';') || block(part))
        .unwrap_or(rest.len());
    if rest.get(end).is_some_and(block) {
        return None;
    }
    let (value, after) = rest.split_at(end);
    Some((name, trim(value), after))
}
/// The name in `var(…)`, and what to take when it is not set.
pub(super) fn reference(inner: &[Part]) -> Option<(&str, Option<&[Part]>)> {
    let comma = inner.iter().position(|part| *part == Part::Sign(','));
    let (name, fallback) = inner.split_at(comma.unwrap_or(inner.len()));
    match trim(name) {
        [Part::Word(name)] if name.starts_with("--") => Some((name, fallback.get(1..))),
        _ => None,
    }
}
/// Whether nothing in a value would make a browser drop it unread.
fn sound(parts: &[Part]) -> bool {
    parts.iter().all(|part| match part {
        Part::Broken => false,
        Part::Call(name, inner) if &**name == "var" => reference(inner).is_some() && sound(inner),
        part => part.inner().is_none_or(sound),
    })
}

impl<'a> Rules<'a> {
    /// The rules of the sheets, the weakest first.
    pub fn read(page: &Page, light: bool, sheets: [&'a [Part]; 2]) -> Self {
        let mut rules = Self {
            rules: Vec::new(),
            claims: HashMap::new(),
            guards: Vec::new(),
            registered: HashMap::new(),
            layers: vec![Vec::new()],
            named: HashMap::new(),
            ranks: Vec::new(),
        };
        let mut walk = Walk {
            rules: &mut rules,
            page,
            light,
            order: 0,
        };
        for sheet in sheets {
            walk.list(
                sheet,
                Spot {
                    outer: None,
                    hits: Rc::default(),
                    guard: None,
                    layer: 0,
                },
            );
        }
        rules.ranks = vec![0; rules.layers.len()];
        rules.rank(0, &mut 0);
        rules
    }
    /// A layer is stronger than the ones inside it, and than the ones before
    /// it.
    fn rank(&mut self, layer: usize, next: &mut usize) {
        for inside in std::mem::take(&mut self.layers[layer]) {
            self.rank(inside, next);
        }
        self.ranks[layer] = *next;
        *next += 1;
    }
    /// What is declared for a place under any of the names, the strongest
    /// first.
    pub fn claims(&self, place: Place, names: &[&str]) -> Vec<Claim<'a>> {
        let mut found: Vec<_> = names
            .iter()
            .filter_map(|name| self.claims.get(name))
            .flatten()
            .filter_map(|claim| {
                let rule = &self.rules[claim.rule];
                let (_, weight) = rule.hits.iter().find(|(hit, _)| *hit == place)?;
                let rank = self.ranks[rule.layer] as isize;
                // Among important ones the order of the layers turns round.
                let rank = if claim.important { -rank } else { rank };
                Some((claim.important, rank, *weight, claim.order, *claim))
            })
            .collect();
        found.sort_by_key(|&(important, rank, weight, order, _)| {
            Reverse((important, rank, weight, order))
        });
        found.into_iter().map(|(.., claim)| claim).collect()
    }
    pub fn guard(&self, claim: Claim) -> Option<usize> {
        self.rules[claim.rule].guard
    }
    pub fn layer(&self, claim: Claim) -> usize {
        self.rules[claim.rule].layer
    }
}

struct Walk<'a, 'p> {
    rules: &'p mut Rules<'a>,
    page: &'p Page,
    light: bool,
    order: usize,
}
impl<'a> Walk<'a, '_> {
    /// A list of rules, at the top of a sheet or in a block that holds one.
    fn list(&mut self, parts: &'a [Part], spot: Spot) {
        let mut rest = ahead(parts);
        while let Some(first) = rest.first() {
            if let Part::At(name) = first {
                rest = ahead(self.at_rule(name, &rest[1..], &spot));
                continue;
            }
            // Here a stray semicolon belongs to the next rule and spoils it.
            let end = rest
                .iter()
                .position(|part| matches!(part, Part::Curly(_)) || part.is_import());
            let Some(end) = end else {
                return;
            };
            if let Part::Curly(inner) = &rest[end] {
                self.style(&rest[..end], inner, &spot);
                rest = &rest[end + 1..];
            } else {
                rest = &rest[end..];
            }
            rest = ahead(rest);
        }
    }
    /// The inside of a style rule: declarations, and rules among them.
    fn block(&mut self, parts: &'a [Part], spot: &Spot) {
        let rule = self.rules.rules.len();
        self.rules.rules.push(Rule {
            hits: spot.hits.clone(),
            guard: spot.guard,
            layer: spot.layer,
        });
        let mut rest = parts;
        while let Some(first) = rest.first() {
            if matches!(first, Part::Space | Part::Sign(';')) {
                rest = &rest[1..];
            } else if let Part::At(name) = first {
                rest = self.at_rule(name, &rest[1..], spot);
            } else if let Some((name, value, after)) = declaration(rest) {
                self.declare(name, value, rule);
                rest = after;
            } else {
                let Some(end) = rest.iter().position(ends) else {
                    return;
                };
                if let Part::Curly(inner) = &rest[end] {
                    self.style(&rest[..end], inner, spot);
                }
                rest = &rest[end + 1..];
            }
        }
    }
    fn style(&mut self, prelude: &'a [Part], inner: &'a [Part], spot: &Spot) {
        let Some(found) = self.page.select(prelude, spot.outer) else {
            return;
        };
        // A rule for nothing on the page can still hold ones for something.
        let nested = |part: &Part| matches!(part, Part::Curly(_));
        if found.hits.is_empty() && !inner.iter().any(nested) {
            return;
        }
        let spot = Spot {
            outer: Some(found.outer),
            hits: Rc::new(found.hits),
            ..*spot
        };
        self.block(inner, &spot);
    }
    fn declare(&mut self, name: &'a str, value: &'a [Part], rule: usize) {
        let (value, important) = match value {
            [value @ .., Part::Sign('!'), last] if last.is_word("important") => (value, true),
            [value @ .., Part::Sign('!'), Part::Space, last] if last.is_word("important") => {
                (value, true)
            }
            _ => (value, false),
        };
        let value = trim(value);
        let custom = name.starts_with("--");
        let name = if custom {
            name
        } else {
            let known = PLAIN.iter().find(|known| known.eq_ignore_ascii_case(name));
            let Some(known) = known.filter(|_| !value.is_empty()) else {
                return;
            };
            known
        };
        let stray = value.contains(&Part::Sign('!'));
        if self.rules.rules[rule].hits.is_empty() || stray || !sound(value) {
            return;
        }
        self.order += 1;
        self.rules.claims.entry(name).or_default().push(Claim {
            name,
            value,
            important,
            order: self.order,
            rule,
        });
    }
    /// The rule `@name` begins; returns what comes after it.
    fn at_rule(&mut self, name: &str, after: &'a [Part], spot: &Spot) -> &'a [Part] {
        let Some(end) = after.iter().position(ends) else {
            return &[];
        };
        let prelude = trim(&after[..end]);
        let rest = &after[end + usize::from(!after[end].is_import())..];
        let Part::Curly(inner) = &after[end] else {
            if name == "layer" {
                for name in commas(prelude) {
                    self.layer(spot.layer, name);
                }
            }
            return rest;
        };
        let mut spot = spot.clone();
        let answer = match name {
            // An imported sheet, which is as if it stood here.
            "import" => Tri::Yes,
            "layer" => {
                let Some(layer) = self.layer(spot.layer, prelude) else {
                    return rest;
                };
                spot.layer = layer;
                Tri::Yes
            }
            "media" => media(prelude, self.light),
            "supports" => supports(prelude, self.page),
            "container" => {
                spot.guard = self.guard(Guard::Container(prelude), spot.guard);
                Tri::Yes
            }
            // Which elements it leaves out is not worked out.
            "scope" => Tri::Unsure,
            "property" => {
                if spot.guard.is_none() {
                    self.register(prelude, inner);
                }
                Tri::No
            }
            _ => Tri::No,
        };
        match answer {
            Tri::No => return rest,
            Tri::Unsure => spot.guard = self.guard(Guard::Unsure, spot.guard),
            Tri::Yes => {}
        }
        if spot.outer.is_some() {
            self.block(inner, &spot);
        } else {
            self.list(inner, spot);
        }
        rest
    }
    fn guard(&mut self, guard: Guard<'a>, around: Option<usize>) -> Option<usize> {
        self.rules.guards.push((guard, around));
        Some(self.rules.guards.len() - 1)
    }
    /// The layer `a.b` inside `at`, a new one without a name.
    fn layer(&mut self, mut at: usize, name: &'a [Part]) -> Option<usize> {
        let names: Vec<_> = name.split(|part| *part == Part::Sign('.')).collect();
        if names.len() > 32 {
            return None;
        }
        for name in names {
            let known = match name {
                [] => None,
                [Part::Word(name)] => Some(&**name),
                _ => return None,
            };
            if let Some(&layer) = known.and_then(|name| self.rules.named.get(&(at, name))) {
                at = layer;
                continue;
            }
            let layer = self.rules.layers.len();
            self.rules.layers.push(Vec::new());
            self.rules.layers[at].push(layer);
            if let Some(name) = known {
                self.rules.named.insert((at, name), layer);
            }
            at = layer;
        }
        Some(at)
    }
    fn register(&mut self, prelude: &'a [Part], inner: &'a [Part]) {
        let [Part::Word(name)] = prelude else {
            return;
        };
        let (mut syntax, mut inherits, mut initial) = (None, None, None);
        for line in inner.split(|part| *part == Part::Sign(';')) {
            let Some((field, value, _)) = declaration(ahead(line)) else {
                continue;
            };
            match (&*field.to_ascii_lowercase(), value) {
                ("syntax", [Part::Text(text)]) => syntax = Some(&**text),
                ("inherits", [word]) if word.is_word("true") => inherits = Some(true),
                ("inherits", [word]) if word.is_word("false") => inherits = Some(false),
                ("initial-value", value) => initial = Some(value),
                _ => {}
            }
        }
        let (Some(syntax), Some(inherits)) = (syntax, inherits) else {
            return;
        };
        let fits = match initial {
            Some(initial) => sound(initial) && paint::fits(syntax, initial) != Ok(false),
            None => syntax.trim() == "*",
        };
        let known = paint::fits(syntax, &[]) != Err(paint::Flaw::Invalid);
        if name.starts_with("--") && known && fits {
            let registered = Registered {
                syntax,
                inherits,
                initial,
            };
            self.rules.registered.insert(name, registered);
        }
    }
}
