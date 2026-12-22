//! What a theme's sheet leaves on Discord's elements: every variable the
//! tables name, the paint of the panels and the picture behind them. It
//! covers what themes use and no more; whatever it cannot work out counts as
//! not set. Every answer below was checked against Chromium's.
use super::{
    condition::{Tri, condition, is_condition},
    paint::{self, Colour, Flaw, Image, Read, Scene},
    roles,
    rules::{Claim, Guard, Rules, reference},
    select::{self, Page, Place, Variant, above, after, before, itself},
    sheet::{self, Part, solid, trim},
};
use std::{collections::HashMap, sync::Arc};

/// How deep brackets and variables may lead into one another while a value is
/// put together.
const DEEPEST: usize = 256;
/// How deep a value may nest once its variables are in place.
const NESTED: usize = 96;
/// How many parts all the values together may be put together from.
const FUEL: usize = 1_000_000;

/// Where a theme's face is set, in the order a theme's own choice wins.
const FONTS: [&str; 7] = [
    "--font",
    "--app-font",
    "--font-primary",
    "--font-display",
    "--font-headline",
    "--dplus-font-ui",
    "--main-font",
];
/// Where the wallpaper is set, before any other name that sounds like it.
const WALLPAPERS: [&str; 10] = [
    "--background-image",
    "--app-bg",
    "--dplus-backdrop",
    "--wallpaper",
    "--theme-background-image",
    "--backgroundImage",
    "--background",
    "--bg-image",
    "--bg-img",
    "--gx-image-bg",
];
const MOST_WALLPAPERS: usize = 80;
/// What the painted panels stand for, and the elements that can paint each.
const SURFACES: [(&str, &[usize]); 4] = [
    (
        "--stellarr-frame",
        &[
            select::FRAME,
            select::GUILDS,
            select::APP,
            select::MOUNT,
            select::BODY,
        ],
    ),
    ("--stellarr-sidebar", &[select::CHANNELS, select::SIDEBAR]),
    ("--stellarr-chat", &[select::CONTENT, select::CHAT]),
    ("--stellarr-input", &[select::INPUT]),
];
/// Discord's own colours for Midnight. A theme may repaint a panel with one.
const MIDNIGHT: &str = "@layer stellarr-default{.theme-midnight{\
    --background-base-lowest:#000;--background-base-lower:#0b0b0c;--background-base-low:#111214}}";
const MIDNIGHT_NAMES: [&str; 3] = [
    "--background-base-lowest",
    "--background-base-lower",
    "--background-base-low",
];

#[derive(Debug, Default)]
pub(super) struct Evaluation {
    /// 0xrrggbbaa of what the theme sets.
    pub colours: HashMap<&'static str, u32>,
    pub picture: Option<Arc<str>>,
    pub font: Option<String>,
}

/// Reads a theme over Discord's page in one of its themes. `names` are the
/// custom properties the sheet declares, in order.
pub(super) fn evaluate<'a>(parts: &'a [Part], names: &[&'a str], variant: Variant) -> Evaluation {
    let light = variant == Variant::Light;
    let scheme = if light { "light" } else { "dark" };
    let midnight = variant == Variant::Midnight;
    let base = sheet::read(&format!(
        ":root{{color-scheme:{scheme};container-name:root;--saturation-factor:1}}{}",
        if midnight { MIDNIGHT } else { "" }
    ));
    let page = Page::new(variant);
    let mut cascade = Cascade {
        rules: Rules::read(&page, light, [&base, parts]),
        light,
        known: HashMap::new(),
        busy: Vec::new(),
        settled: HashMap::new(),
        containers: HashMap::new(),
        fuel: FUEL,
        depth: 0,
    };
    let mut found = Evaluation {
        picture: cascade.picture(names),
        font: cascade.typeface(),
        ..Evaluation::default()
    };
    for (name, elements) in SURFACES {
        if let Ok(Some(colour)) = cascade.surface(elements) {
            found.colours.insert(name, colour);
        }
    }
    let backdrop = cascade.images(itself(select::BODY)).ok();
    if let Some(colour) = backdrop.and_then(|images| paint::gradient(&images)) {
        found.colours.insert("--stellarr-backdrop", colour);
    }
    if let Some(colour) = cascade.colour(itself(select::MESSAGE), true) {
        found.colours.insert("--stellarr-message", colour.packed());
    }
    let probe = itself(select::PROBE);
    let scene = Scene {
        dark: cascade.dark(probe),
        current: None,
    };
    for name in roles::variables() {
        if midnight && MIDNIGHT_NAMES.contains(&name) && !names.contains(&name) {
            continue;
        }
        if let Computed::Set(value, _) = cascade.custom(probe, name)
            && let Ok(colour) = paint::colour(&value, scene)
        {
            found.colours.insert(name, colour.packed());
        }
    }
    found
}

/// A custom property on an element.
#[derive(Clone, Debug)]
enum Computed {
    /// With the number of parts in it.
    Set(Arc<[Part]>, usize),
    Unset,
    Unsure,
}
/// What an element itself declares for a property that is not custom.
enum Own<T> {
    Set(T),
    Initial,
    Inherit,
    /// Nothing, which inherits or not as the property does.
    Unset,
    Unsure,
}
/// The words that mean the same for every property.
fn keyword(value: &[Part]) -> Option<&'static str> {
    let [word @ Part::Word(_)] = value else {
        return None;
    };
    ["initial", "inherit", "unset", "revert", "revert-layer"]
        .into_iter()
        .find(|keyword| word.is_word(keyword))
}
fn has_reference(parts: &[Part]) -> bool {
    parts.iter().any(|part| {
        matches!(part, Part::Call(name, _) if &**name == "var")
            || part.inner().is_some_and(has_reference)
    })
}
/// How many parts there are, and how deep they nest.
fn weigh(parts: &[Part]) -> (usize, usize) {
    parts.iter().fold((0, 0), |(size, depth), part| {
        let (inner, below) = part.inner().map_or((0, 0), |inner| {
            let (size, depth) = weigh(inner);
            (size, depth + 1)
        });
        (size + 1 + inner, depth.max(below))
    })
}
fn first_picture(parts: &[Part]) -> Option<Arc<str>> {
    parts.iter().find_map(|part| match part {
        Part::Url(address) => Some(address.clone()),
        part => part.inner().and_then(first_picture),
    })
}

/// What an element is to container queries.
struct Container {
    /// The names it goes by, None when they are not known.
    names: Option<Vec<Arc<str>>>,
    /// Whether it has a size to ask for.
    sized: Tri,
}
struct Cascade<'a> {
    rules: Rules<'a>,
    light: bool,
    known: HashMap<(Place, &'a str), Computed>,
    /// The properties being worked out, and whether each came to wait for
    /// itself.
    busy: Vec<(Place, &'a str, bool)>,
    /// What each container query answers for a place.
    settled: HashMap<(usize, Place), Tri>,
    containers: HashMap<Place, Container>,
    fuel: usize,
    depth: usize,
}
impl<'a> Cascade<'a> {
    fn custom(&mut self, at: Place, name: &'a str) -> Computed {
        if let Some(known) = self.known.get(&(at, name)) {
            return known.clone();
        }
        let waiting = |entry: &(Place, &str, bool)| (entry.0, entry.1) == (at, name);
        if let Some(from) = self.busy.iter().position(waiting) {
            for entry in &mut self.busy[from..] {
                entry.2 = true;
            }
            return Computed::Unset;
        }
        self.busy.push((at, name, false));
        let mut found = self.declared(at, name);
        if self.busy.pop().is_some_and(|(.., circular)| circular) {
            found = Computed::Unset;
        }
        self.known.insert((at, name), found.clone());
        found
    }
    /// What is declared for a place under conditions that hold, the
    /// strongest first, each with its layer and whether it is certain.
    fn live(&mut self, at: Place, names: &[&str]) -> Vec<(Claim<'a>, usize, bool)> {
        let mut claims = Vec::new();
        for claim in self.rules.claims(at, names) {
            let answer = self.allowed(self.rules.guard(claim), at);
            if answer != Tri::No {
                claims.push((claim, self.rules.layer(claim), answer == Tri::Yes));
            }
        }
        claims
    }
    fn declared(&mut self, at: Place, name: &'a str) -> Computed {
        let registered = self.rules.registered.get(name).copied();
        // The layers `revert-layer` gave up.
        let mut left = Vec::new();
        for (claim, layer, certain) in self.live(at, &[name]) {
            if left.contains(&layer) {
                continue;
            }
            if !certain {
                return Computed::Unsure;
            }
            let value = match self.filled(at, claim.value) {
                Ok(value) => value,
                Err(Flaw::Unsure) => return Computed::Unsure,
                // Only a registered property falls back on its parent's.
                Err(Flaw::Invalid) if registered.is_none() => return Computed::Unset,
                Err(Flaw::Invalid) => break,
            };
            let value = trim(&value);
            match keyword(value) {
                Some("revert-layer") => {
                    left.push(layer);
                    continue;
                }
                Some("initial") => return self.initial(name),
                Some("inherit") => return self.inherited(at, name),
                Some(_) => break,
                None => {}
            }
            match registered.map(|registered| paint::fits(registered.syntax, value)) {
                None | Some(Ok(true)) => {}
                Some(Ok(false)) => break,
                Some(Err(_)) => return Computed::Unsure,
            }
            let (size, depth) = weigh(value);
            if depth > NESTED {
                return Computed::Unsure;
            }
            return Computed::Set(value.into(), size);
        }
        if registered.is_some_and(|registered| !registered.inherits) {
            self.initial(name)
        } else {
            self.inherited(at, name)
        }
    }
    fn inherited(&mut self, at: Place, name: &'a str) -> Computed {
        match above(at) {
            Some(parent) => self.custom(parent, name),
            None => self.initial(name),
        }
    }
    fn initial(&self, name: &str) -> Computed {
        let registered = self.rules.registered.get(name);
        match registered.and_then(|registered| registered.initial) {
            Some(value) => Computed::Set(value.into(), weigh(value).0),
            None => Computed::Unset,
        }
    }
    /// A value with its variables in place. Invalid when one is not set.
    fn filled(&mut self, at: Place, parts: &'a [Part]) -> Read<Vec<Part>> {
        if self.depth == DEEPEST {
            return Err(Flaw::Unsure);
        }
        self.depth += 1;
        let filled = self.filled_here(at, parts);
        self.depth -= 1;
        filled
    }
    fn filled_here(&mut self, at: Place, parts: &'a [Part]) -> Read<Vec<Part>> {
        let mut out = Vec::with_capacity(parts.len());
        for part in parts {
            self.spend(1)?;
            out.push(match part {
                Part::Call(name, inner) if &**name == "var" => {
                    let (name, fallback) = reference(inner).ok_or(Flaw::Invalid)?;
                    match self.custom(at, name) {
                        Computed::Set(value, size) => {
                            self.spend(size)?;
                            out.extend(value.iter().cloned());
                        }
                        Computed::Unsure => return Err(Flaw::Unsure),
                        Computed::Unset => {
                            out.extend(self.filled(at, fallback.ok_or(Flaw::Invalid)?)?);
                        }
                    }
                    continue;
                }
                Part::Call(name, _)
                    if matches!(&**name, "env" | "if" | "attr" | "inherit")
                        || name.starts_with("--") =>
                {
                    return Err(Flaw::Unsure);
                }
                Part::Call(name, inner) => Part::Call(name.clone(), self.filled(at, inner)?),
                Part::Round(inner) => Part::Round(self.filled(at, inner)?),
                Part::Square(inner) => Part::Square(self.filled(at, inner)?),
                Part::Curly(inner) => Part::Curly(self.filled(at, inner)?),
                part => part.clone(),
            });
        }
        Ok(out)
    }
    fn spend(&mut self, parts: usize) -> Read<()> {
        self.fuel = self.fuel.checked_sub(parts).ok_or(Flaw::Unsure)?;
        Ok(())
    }

    /// Whether the conditions around a rule hold for a place.
    fn allowed(&mut self, mut guard: Option<usize>, at: Place) -> Tri {
        let mut answer = Tri::Yes;
        while let Some(index) = guard {
            let (this, around) = self.rules.guards[index];
            guard = around;
            answer = answer.min(match this {
                Guard::Unsure => Tri::Unsure,
                Guard::Container(prelude) => match self.settled.get(&(index, at)) {
                    Some(&settled) => settled,
                    None => {
                        let found = self.contained(prelude, at).unwrap_or(Tri::No);
                        self.settled.insert((index, at), found);
                        found
                    }
                },
            });
        }
        answer
    }
    /// What `@container` asks of the nearest element around a place that is
    /// the container it means.
    fn contained(&mut self, prelude: &'a [Part], at: Place) -> Option<Tri> {
        let parts = solid(prelude);
        let (name, test) = match &parts[..] {
            [not, ..] if not.is_word("not") => (None, &parts[..]),
            [Part::Word(name), test @ ..] => (Some(name), test),
            test => (None, test),
        };
        let sized = asks_size(test);
        let mut next = above(at);
        let container = loop {
            let place = next?;
            next = above(place);
            match self.container(place, name, sized) {
                Tri::No => {}
                Tri::Unsure => return Some(Tri::Unsure),
                Tri::Yes => break place,
            }
        };
        // How large the element would be is not worked out.
        if sized || test.is_empty() {
            return Some(Tri::Unsure);
        }
        condition(test, &mut |part| match part {
            Part::Call(name, inner) if &**name == "style" => self.styled(container, inner),
            Part::Call(..) => Some(Tri::Unsure),
            _ => None,
        })
    }
    /// Whether an element goes by a container's name, and whether it can be
    /// asked for its size.
    fn container(&mut self, at: Place, name: Option<&Arc<str>>, sized: bool) -> Tri {
        if !self.containers.contains_key(&at) {
            let names = self.own(at, &["container-name", "container"], |_, value| {
                let names = value.iter().take_while(|part| **part != Part::Sign('/'));
                Ok(names
                    .filter_map(|part| match part {
                        Part::Word(name) => Some(name.clone()),
                        _ => None,
                    })
                    .collect())
            });
            let names = match names {
                Own::Set(names) => Some(names),
                Own::Unsure => None,
                _ => Some(Vec::new()),
            };
            let sized = self.own(at, &["container-type", "container"], |name, value| {
                let mut kinds = value
                    .iter()
                    .skip_while(|part| name == "container" && **part != Part::Sign('/'));
                Ok(kinds.any(|part| part.is_word("size") || part.is_word("inline-size")))
            });
            let sized = match sized {
                Own::Set(sized) => sized.into(),
                Own::Unsure => Tri::Unsure,
                _ => Tri::No,
            };
            self.containers.insert(at, Container { names, sized });
        }
        let known = &self.containers[&at];
        let named = name.map_or(Tri::Yes, |name| {
            let names = known.names.as_ref();
            names.map_or(Tri::Unsure, |names| names.contains(name).into())
        });
        if sized { named.min(known.sized) } else { named }
    }
    /// What `style(…)` asks of a container.
    fn styled(&mut self, at: Place, inner: &'a [Part]) -> Option<Tri> {
        if is_condition(inner) {
            return condition(&solid(inner), &mut |part| match part {
                Part::Round(inner) => self.styled(at, inner),
                _ => None,
            });
        }
        let (Part::Word(name), rest) = trim(inner).split_first()? else {
            return Some(Tri::Unsure);
        };
        if !name.starts_with("--") {
            return Some(Tri::Unsure);
        }
        let want = match trim(rest) {
            [] => None,
            [Part::Sign(':'), want @ ..] => match self.filled(at, want) {
                Ok(want) if keyword(trim(&want)).is_none() => Some(want),
                Err(Flaw::Invalid) => return Some(Tri::No),
                _ => return Some(Tri::Unsure),
            },
            _ => return Some(Tri::Unsure),
        };
        Some(match self.custom(at, name) {
            Computed::Set(have, _) => want.is_none_or(|want| solid(&have) == solid(&want)).into(),
            Computed::Unset => Tri::No,
            Computed::Unsure => Tri::Unsure,
        })
    }

    /// The first of a place's declarations that `read` makes sense of.
    fn own<T>(
        &mut self,
        at: Place,
        names: &[&str],
        read: impl Fn(&str, &[Part]) -> Read<T>,
    ) -> Own<T> {
        let mut left = Vec::new();
        for (claim, layer, certain) in self.live(at, &[names, &["all"]].concat()) {
            if left.contains(&layer) {
                continue;
            }
            if !certain {
                return Own::Unsure;
            }
            // A browser drops what is wrong as it reads the sheet, unless a
            // variable hides it until now.
            let late = has_reference(claim.value);
            let value = match late.then(|| self.filled(at, claim.value)).transpose() {
                Ok(value) => value,
                Err(Flaw::Unsure) => return Own::Unsure,
                Err(Flaw::Invalid) => return Own::Unset,
            };
            let value = value.as_deref().map_or(claim.value, trim);
            match keyword(value) {
                Some("revert-layer") => {
                    left.push(layer);
                    continue;
                }
                Some("initial") => return Own::Initial,
                Some("inherit") => return Own::Inherit,
                Some(_) => return Own::Unset,
                None => {}
            }
            let read = if claim.name == "all" {
                Err(Flaw::Invalid)
            } else {
                read(claim.name, value)
            };
            match read {
                Ok(found) => return Own::Set(found),
                Err(Flaw::Unsure) => return Own::Unsure,
                Err(Flaw::Invalid) if late => return Own::Unset,
                Err(Flaw::Invalid) => {}
            }
        }
        Own::Unset
    }
    /// Whether the colours for the dark apply; None when it is not known.
    fn dark(&mut self, at: Place) -> Option<bool> {
        let light = self.light;
        let own = self.own(at, &["color-scheme"], |_, value| {
            let has = |scheme| value.iter().any(|part| part.is_word(scheme));
            let words = |part: &Part| matches!(part, Part::Word(_) | Part::Space);
            if !value.iter().all(words) {
                return Err(Flaw::Invalid);
            }
            // With both the page takes the person's, which is the variant's.
            Ok(has("dark") && !(light && has("light")))
        });
        match own {
            Own::Set(dark) => Some(dark),
            Own::Initial => Some(false),
            Own::Unsure => None,
            Own::Inherit | Own::Unset => above(at).map_or(Some(false), |above| self.dark(above)),
        }
    }
    /// The text colour, None when it is not known. `below` takes only one
    /// set inside the app's layers, not one that merely runs down to them.
    fn colour(&mut self, at: Place, below: bool) -> Option<Colour> {
        if below && at == itself(select::PARENT) {
            return None;
        }
        let dark = self.dark(at);
        let first = dark.map(|dark| Colour::srgb([f64::from(u8::from(dark)); 3], 1.));
        let current = above(at).map_or(first, |above| self.colour(above, below));
        let scene = Scene { dark, current };
        match self.own(at, &["color"], |_, value| paint::colour(value, scene)) {
            Own::Set(colour) => Some(colour),
            Own::Initial => first,
            Own::Inherit | Own::Unset => current,
            Own::Unsure => None,
        }
    }
    fn scene(&mut self, at: Place) -> Scene {
        Scene {
            dark: self.dark(at),
            current: self.colour(at, false),
        }
    }
    fn back(&mut self, at: Place) -> Read<Colour> {
        let scene = self.scene(at);
        let clear = Ok(Colour::srgb([0.; 3], 0.));
        let names = ["background", "background-color"];
        let own = self.own(at, &names, |name, value| match name {
            "background" => paint::background(value, scene)?.colour.unwrap_or(clear),
            _ => paint::colour(value, scene),
        });
        match own {
            Own::Set(colour) => Ok(colour),
            Own::Inherit => above(at).map_or(clear, |above| self.back(above)),
            Own::Initial | Own::Unset => clear,
            Own::Unsure => Err(Flaw::Unsure),
        }
    }
    fn images(&mut self, at: Place) -> Read<Vec<Image>> {
        let scene = self.scene(at);
        let names = ["background", "background-image"];
        let own = self.own(at, &names, |name, value| match name {
            "background" => Ok(paint::background(value, scene)?.images),
            _ => paint::images(value, scene),
        });
        match own {
            Own::Set(images) => Ok(images),
            Own::Inherit => above(at).map_or(Ok(Vec::new()), |above| self.images(above)),
            Own::Initial | Own::Unset => Ok(Vec::new()),
            Own::Unsure => Err(Flaw::Unsure),
        }
    }
    /// The solid colour of the first of the elements that is painted.
    fn surface(&mut self, elements: &[usize]) -> Read<Option<u32>> {
        for &element in elements {
            let at = itself(element);
            let colour = self.back(at)?.packed();
            if colour & 255 > 0 {
                return Ok(Some(colour));
            }
            if let Some(colour) = paint::gradient(&self.images(at)?) {
                return Ok(Some(colour));
            }
        }
        Ok(None)
    }
    /// Whether a `::before` or an `::after` is there at all.
    fn is_shown(&mut self, at: Place) -> bool {
        let shown = self.own(at, &["content"], |_, value| {
            Ok(!matches!(value, [part] if part.is_word("none") || part.is_word("normal")))
        });
        matches!(shown, Own::Set(true))
    }
    /// The wallpaper: a picture painted behind the app, on an element or on
    /// the layer older themes generate for it, or else in a variable.
    fn picture(&mut self, names: &[&'a str]) -> Option<Arc<str>> {
        for element in [
            select::FRAME,
            select::APP,
            select::MOUNT,
            select::CONTENT,
            select::CHAT,
            select::BODY,
        ] {
            let generated = [before(element), after(element)];
            let generated = generated.into_iter().filter(|_| element != select::BODY);
            for at in [itself(element)].into_iter().chain(generated) {
                if at != itself(element) && !self.is_shown(at) {
                    continue;
                }
                for image in self.images(at).unwrap_or_default() {
                    if let Image::Picture(address) = image {
                        return Some(address);
                    }
                }
            }
        }
        let mut tried: Vec<&'a str> = WALLPAPERS.to_vec();
        for name in names {
            let lower = name.to_ascii_lowercase();
            let alike = ["background", "backdrop", "wallpaper", "bg"];
            if alike.iter().any(|word| lower.contains(word)) && !tried.contains(name) {
                tried.push(name);
            }
            if tried.len() == MOST_WALLPAPERS {
                break;
            }
        }
        tried
            .into_iter()
            .find_map(|name| match self.custom(itself(select::PROBE), name) {
                Computed::Set(value, _) => first_picture(&value),
                _ => None,
            })
    }
    fn typeface(&mut self) -> Option<String> {
        let probe = itself(select::PROBE);
        let named = FONTS
            .into_iter()
            .find_map(|name| match self.custom(probe, name) {
                Computed::Set(value, _) => paint::typeface(&value),
                _ => None,
            });
        named.or_else(|| self.family(itself(select::MESSAGE)))
    }
    fn family(&mut self, at: Place) -> Option<String> {
        let own = self.own(at, &["font", "font-family"], |name, value| match name {
            "font" => paint::font(value),
            _ => paint::family(value),
        });
        match own {
            Own::Set(family) => Some(family),
            Own::Inherit | Own::Unset => above(at).and_then(|above| self.family(above)),
            Own::Initial | Own::Unsure => None,
        }
    }
}
fn asks_size(test: &[&Part]) -> bool {
    test.iter().any(|part| match part {
        Part::Round(inner) => !is_condition(inner) || asks_size(&solid(inner)),
        _ => false,
    })
}
