//! The web's shared controls, `@stellarr/ui` on this app's tokens, painted
//! in one place: buttons, switches, checkboxes, joined pills, the box of a
//! text field, the way out of a dialog and the ring keyboard focus draws.
//!
//! A scene asks for a [`Kit`] with [`ChatScene::kit`]: where the control
//! stands, which sets the button's shape and type as the web's scopes do,
//! and the flat colour under it, which what fades or washes is mixed with.
//! It lays the control out with the sizes given here and paints it in the
//! [`State`] its own input handling found.
use super::*;
use crate::appearance::{Tones, blend};
use crate::settings_frame::FINGER;
use stellarr_ui::icons::{FIELD_CLOCK, draw as icon, field_clock};
use stellarr_ui::motion::{BASE, Calm, Curve, FAST, Keyframes, Pose, STANDARD, Timing};
use stellarr_ui::text::{Face, LineBox, baseline, centred};
mod colour;
mod question;
mod range;
#[allow(dead_code, reason = "the panes with a list of choices take it next")]
mod select;
#[allow(dead_code, reason = "the voice and wallpaper panes take it next")]
mod slider;
#[cfg(test)]
mod tests;
#[allow(dead_code, reason = "the panes with a disabled control take it next")]
mod tip;
pub(crate) use colour::{Anchor, Colour, Tint};
pub(crate) use question::{
    Answer, Asked, Asking, Line, Needs, Question, Reply, Stop, Subject, typed_face,
};
#[allow(unused_imports, reason = "as the modules above")]
pub(crate) use {
    select::{Choice, Pick, Select, Spot, native_height, select_height},
    slider::Range,
};

/// The window as the stylesheets' queries tell it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Screen {
    pub w: u32,
    pub h: u32,
    /// A finger is the main pointer (`pointer: coarse`).
    pub touch: bool,
    /// What a border of one pixel takes of a height, in 1/64 px, see
    /// [`stellarr_ui::paint::border_tall`].
    pub edge: i32,
    /// The display's scale is not 100 %, see [`Type::parts`].
    pub fine: bool,
}
impl Screen {
    /// For a mouse, and a scale that is whole.
    pub const fn of(w: u32, h: u32) -> Self {
        Self {
            w,
            h,
            touch: false,
            edge: 64,
            fine: false,
        }
    }
    pub fn phone(self) -> bool {
        self.w <= 767
    }
    /// Whether what is typed in or picked from is in a finger's size, which a
    /// phone has whatever its pointer is.
    pub fn large(self) -> bool {
        self.phone() || self.touch
    }
    /// `--ui-button-min-height`: how tall a button of `tall` px is.
    pub fn button(self, tall: u32) -> u32 {
        tall.max(if self.touch { FINGER } else { 0 })
    }
}

/// Whose button tokens apply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    /// The room, the rail and anything else without tokens of its own: a
    /// full pill, 13/600, filled with the pressed surface.
    Room,
    /// `.dlg-foot`: the room's, at 14 px.
    Foot,
    /// `.sv`: a settings sheet, 13/550 on corners of 8 px.
    Sheet,
    /// The create-server steps: the sheet's, at 14 px.
    Steps,
    /// `ConfirmDialog` and `CreateDialog`: as the steps, and an answer that
    /// cannot be given yet is neutral rather than a dimmed accent or red.
    Dialog,
    /// `AuthControls`: the account screens and the steps that confirm who
    /// someone is, 44 px high at 15 px.
    Auth,
}

/// The button's variants.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Look {
    Primary,
    /// `secondary`: a filled neutral.
    Plain,
    /// `quiet`: bare until pointed at.
    Quiet,
    /// `danger`: outlined.
    Danger,
    /// `danger-solid`: the answer that destroys.
    Destroy,
    /// The main button for a moment after its deed, such as "Copied".
    Done,
}
impl Look {
    /// How wide its borders are, both sides together. Every variant but the
    /// main and the quiet one has them, drawn or not, and they take up room.
    pub fn border(self) -> u32 {
        2 * u32::from(!matches!(self, Look::Primary | Look::Quiet | Look::Done))
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Button<'a> {
    pub look: Look,
    pub label: &'a str,
    /// An icon before the label and its size, or alone without one.
    pub icon: Option<(&'a str, u32)>,
    /// `size="sm"`.
    pub small: bool,
    /// What it does is running: a spinner turns in the icon's place.
    pub busy: bool,
    /// Set where the web gives this one a text size of its own.
    pub face: Option<Face>,
    /// Set where the web gives this one a gap of its own after the icon.
    pub gap: Option<u32>,
    /// How far under the whole pixel of its box it begins, in 64ths: the
    /// icon and the label each take the nearest pixel of their own.
    pub rest: i32,
}
impl<'a> Button<'a> {
    pub fn new(look: Look, label: &'a str) -> Self {
        Self {
            look,
            label,
            icon: None,
            small: false,
            busy: false,
            face: None,
            gap: None,
            rest: 0,
        }
    }
    pub fn face(self, face: Face) -> Self {
        Self {
            face: Some(face),
            ..self
        }
    }
    pub fn small(self) -> Self {
        Self {
            small: true,
            ..self
        }
    }
    #[allow(dead_code, reason = "the panes that wait for the server take it next")]
    pub fn busy(self, busy: bool) -> Self {
        Self { busy, ..self }
    }
    pub fn icon(self, name: &'a str, size: u32) -> Self {
        Self {
            icon: Some((name, size)),
            ..self
        }
    }
    /// The icon and its size; a spinner has no name.
    fn lead(&self) -> Option<(Option<&'a str>, u32)> {
        if self.busy {
            return Some((None, self.icon.map_or(14, |(_, size)| size)));
        }
        self.icon.map(|(name, size)| (Some(name), size))
    }
    /// The solid edge it stands on. Tools and outlined buttons stay flat.
    fn edge(&self) -> i32 {
        match self.look {
            Look::Quiet | Look::Danger => 0,
            _ if self.label.is_empty() => 0,
            _ if self.small => 2,
            _ => 3,
        }
    }
}

/// What is happening to a control.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub(crate) struct State {
    /// The pointer is on it.
    pub hot: bool,
    /// The press that began on it is still held.
    pub down: bool,
    /// It has the keyboard: see [`ChatScene::keyed`].
    pub focus: bool,
    /// It cannot be used.
    pub off: bool,
}

impl Place {
    pub fn face(self, b: &Button) -> Face {
        if let Some(face) = b.face {
            return face;
        }
        match (self, b.look) {
            (Place::Auth, Look::Primary) if b.small => Face::new(14, 600),
            (Place::Auth, _) if b.small => Face::new(14, 500),
            (Place::Room, _) => Face::new(13, 600),
            (Place::Foot, _) => Face::new(14, 600),
            (Place::Sheet, _) => Face::new(13, 550),
            (Place::Steps | Place::Dialog, _) => Face::new(14, 550),
            (Place::Auth, Look::Primary) => Face::new(15, 600),
            (Place::Auth, _) => Face::new(15, 500),
        }
    }
    fn radius(self, r: Rect) -> u32 {
        match self {
            Place::Room | Place::Foot => r.height / 2,
            Place::Auth => 10,
            _ => 8,
        }
    }
    fn gap(self, b: &Button) -> u32 {
        b.gap.unwrap_or(if self == Place::Auth { 9 } else { 7 })
    }
    /// A button's height. The edge hangs below, outside it.
    pub fn height(self, b: &Button) -> u32 {
        match (self, b.small) {
            (Place::Auth, true) => 36,
            (Place::Auth, false) => 44,
            (_, true) => 32,
            (_, false) => 36,
        }
    }
    /// The width of a button as wide as its words.
    pub fn width(self, b: &Button) -> u32 {
        let pad = match (self, b.small) {
            (Place::Room | Place::Foot, false) => 18,
            (Place::Sheet | Place::Auth, true) => 12,
            (_, true) => 14,
            (_, false) => 16,
        };
        let line = match self {
            Place::Auth => 0,
            _ => b.look.border(),
        };
        self.content(b) + 2 * pad + line
    }
    fn content(self, b: &Button) -> u32 {
        let words = if b.label.is_empty() {
            0
        } else {
            self.face(b).width(b.label)
        };
        let icon = b.lead().map_or(0, |(_, size)| size);
        icon + words
            + if icon > 0 && words > 0 {
                self.gap(b)
            } else {
                0
            }
    }
}

/// The colours the controls of one place are painted with.
pub(crate) struct Kit<'a> {
    colors: &'a [Color; 16],
    tones: &'a Tones,
    /// `color-scheme`, which the browser's own controls follow.
    light: bool,
    place: Place,
    ground: Color,
    /// The window is a phone's, where a list's field has larger text.
    phone: bool,
}

/// `top`, `share` out of 100 opaque, over `below`.
fn wash(below: Color, top: Color, share: u32) -> Color {
    let f = |a: u8, b: u8| ((u32::from(a) * (100 - share) + u32::from(b) * share + 50) / 100) as u8;
    Color::rgb(f(below.r, top.r), f(below.g, top.g), f(below.b, top.b))
}
/// A see-through colour over an opaque one.
fn over(below: Color, top: Color) -> Color {
    let a = u32::from(top.a);
    let f = |x: u8, y: u8| ((u32::from(x) * (255 - a) + u32::from(y) * a + 127) / 255) as u8;
    Color::rgb(f(below.r, top.r), f(below.g, top.g), f(below.b, top.b))
}
/// `c` with an alpha of its own, where what is below shows through.
fn glass(c: Color, a: u8) -> Color {
    Color::rgba(c.r, c.g, c.b, a)
}
/// Hundredths of a pixel, rounded.
fn px(hundredths: u32) -> i32 {
    ((hundredths + 50) / 100) as i32
}
fn foot(r: Rect) -> i32 {
    r.y + r.height as i32
}
fn grown(r: Rect, by: u32) -> Rect {
    Rect::new(
        r.x - by as i32,
        r.y - by as i32,
        r.width + 2 * by,
        r.height + 2 * by,
    )
}

/// `transition: background, color` at `var(--dur-fast)`, which nearly every
/// control of the web's has: the ground and the ink on their way from what
/// `id` wore last. No ground is a see-through one.
pub(crate) fn turning(
    s: &mut Surface,
    name: &str,
    id: impl std::hash::Hash,
    ground: Option<Color>,
    ink: Color,
) -> (Color, Color) {
    let ground = s.ease(name, ("ground", &id), ground.unwrap_or_default(), FAST);
    (ground, s.ease(name, ("ink", &id), ink, FAST))
}

/// How a button is painted, before it fades.
struct Coat {
    fill: Option<Color>,
    line: Option<Color>,
    ink: Color,
    edge: Color,
}

impl<'a> Kit<'a> {
    /// In the default theme's dark scheme.
    #[cfg(test)]
    pub fn fresh(place: Place, ground: Color) -> Kit<'static> {
        let (colors, tones) = crate::appearance::first();
        Kit::of(colors, tones, false, place, ground)
    }
    /// In the colours of a theme, for a screen that is there before anyone
    /// is signed in. Elsewhere [`ChatScene::kit`].
    pub(crate) fn of(
        colors: &'a [Color; 16],
        tones: &'a Tones,
        light: bool,
        place: Place,
        ground: Color,
    ) -> Self {
        let slot = ground.role_slot();
        Self {
            colors,
            tones,
            light,
            place,
            ground: slot.map_or(ground, |i| colors[usize::from(i)]),
            phone: false,
        }
    }
    pub(crate) fn on(self, screen: Screen) -> Self {
        let phone = screen.phone();
        Self { phone, ..self }
    }
    /// A palette role as this theme paints it.
    fn real(&self, c: Color) -> Color {
        c.role_slot().map_or(c, |i| self.colors[usize::from(i)])
    }
    /// `--accent-soft`, which shows what is below through.
    pub fn soft(&self) -> Color {
        self.faint(BRAND, if self.light { 31 } else { 36 })
    }
    /// A colour of this theme at `alpha` out of 255.
    pub fn faint(&self, c: Color, alpha: u8) -> Color {
        glass(self.real(c), alpha)
    }
    fn coat(&self, b: &Button, hot: bool, down: bool, off: bool) -> Coat {
        let t = self.tones;
        let (ink, auth) = (self.real(INK), self.place == Place::Auth);
        let sheet = !auth && !matches!(self.place, Place::Room | Place::Foot);
        // `.sv` washes with the text, the rest of the app with a surface.
        let neutral = match self.place {
            Place::Foot => self.real(OVER),
            _ => t.surface_active,
        };
        let filled = |hot: bool| match (sheet, hot) {
            (true, false) => wash(self.ground, ink, 8),
            (true, true) => wash(self.ground, ink, 13),
            (false, false) => neutral,
            (false, true) => blend(neutral, 86, ink),
        };
        let bare = Coat {
            fill: None,
            line: None,
            ink,
            edge: t.neutral_edge,
        };
        let answers = matches!(self.place, Place::Dialog | Place::Steps);
        if off && answers && matches!(b.look, Look::Primary | Look::Destroy) {
            return Coat {
                fill: Some(filled(false)),
                ink: self.real(DIM),
                ..bare
            };
        }
        match b.look {
            Look::Primary => Coat {
                fill: Some(if auth && down {
                    t.accent_quiet
                } else if hot {
                    t.accent_hover
                } else {
                    self.real(BRAND)
                }),
                ink: self.real(ON_BRAND),
                edge: if off { t.neutral_edge } else { t.accent_edge },
                ..bare
            },
            Look::Done => Coat {
                fill: Some(t.live_line),
                ink: self.real(ON_BRAND),
                // `--live-edge`.
                edge: blend(t.live_line, 55, rgb(0, 0, 0)),
                ..bare
            },
            Look::Plain if auth => Coat {
                fill: Some(self.real(if hot { OVER } else { PANEL })),
                line: Some(self.real(LINE)),
                ..bare
            },
            Look::Plain => Coat {
                fill: Some(filled(hot)),
                ..bare
            },
            Look::Quiet => Coat {
                fill: hot.then(|| {
                    if sheet {
                        wash(self.ground, ink, 8)
                    } else {
                        self.real(OVER)
                    }
                }),
                ink: match (hot, sheet) {
                    (true, _) => ink,
                    (false, true) => self.real(BODY),
                    (false, false) => self.real(DIM),
                },
                ..bare
            },
            Look::Danger => Coat {
                fill: hot.then(|| over(self.ground, t.danger_soft)),
                line: Some(t.danger_line),
                ink: self.real(RED),
                ..bare
            },
            Look::Destroy => Coat {
                fill: Some(if hot {
                    blend(t.danger_line, 86, WHITE)
                } else {
                    t.danger_line
                }),
                ink: WHITE,
                edge: if off { t.neutral_edge } else { t.danger_edge },
                ..bare
            },
        }
    }
    /// How opaque a button that cannot be used is, out of 100.
    fn faded(&self, look: Look) -> u32 {
        match (self.place, look) {
            (Place::Dialog | Place::Steps, Look::Primary | Look::Destroy) => 100,
            (Place::Room | Place::Foot, Look::Plain) => 40,
            (Place::Room | Place::Foot, _) => 100,
            (Place::Auth, _) => 65,
            _ => 45,
        }
    }
    /// A button filling `r`: its face on the solid edge, which hangs up to
    /// 3 px below `r`, and sunk onto it while held down.
    pub fn button(&self, s: &mut Surface, r: Rect, b: &Button, at: State) {
        let hot = at.hot && !at.off;
        let mut coat = self.coat(b, hot, hot && at.down, at.off);
        if at.off {
            let keep = self.faded(b.look);
            let fade = |c| wash(self.ground, c, keep);
            coat = Coat {
                fill: coat.fill.map(fade),
                line: coat.line.map(fade),
                ink: fade(coat.ink),
                edge: fade(coat.edge),
            };
        }
        let (edge, sunk) = (b.edge(), hot && at.down);
        let radius = self.radius(r, b);
        let id = (s.spot(r), r.width, b.label);
        // Only the account screens' own buttons have a rule for less motion.
        let (tint, press) = if self.place == Place::Auth {
            let press = Timing::new(100, STANDARD);
            (FAST.calm(Calm::None), press.calm(Calm::None))
        } else {
            (FAST, FAST)
        };
        let fill = s.ease("button fill", id, coat.fill.unwrap_or_default(), tint);
        let line = s.ease("button line", id, coat.line.unwrap_or_default(), tint);
        let ink = s.ease("button ink", id, coat.ink, tint);
        let sink = if sunk { edge as f32 } else { 0. };
        let sink = s.ease("button sink", id, sink, press).round() as i32;
        let face = Rect::new(r.x, r.y + sink, r.width, r.height);
        if sink < edge {
            let under = Rect::new(r.x, r.y + edge, r.width, r.height);
            s.rounded(under, radius, coat.edge);
        }
        s.rounded(face, radius, fill);
        s.border(face, radius, 1, line);
        // The account screens' secondary buttons quieten their icons.
        let quiet = self.place == Place::Auth && b.look == Look::Plain;
        let mark = match (quiet, at.off) {
            (false, _) => ink,
            (_, false) => self.real(BODY),
            (_, true) => wash(self.ground, self.real(BODY), self.faded(b.look)),
        };
        self.words(s, face, b, ink, mark);
        if at.focus && !at.off {
            if self.place == Place::Auth {
                self.accent_ring(s, face, radius)
            } else {
                self.ring(s, face, radius)
            }
        }
    }
    fn radius(&self, r: Rect, b: &Button) -> u32 {
        // An icon alone is a tool, cornered whatever the place.
        if b.label.is_empty() {
            6
        } else {
            self.place.radius(r)
        }
    }
    /// The icon and the label, centred together: the icon on the pixel nearest
    /// to its place, the letters from their own part of one.
    fn words(&self, s: &mut Surface, r: Rect, b: &Button, ink: Color, mark: Color) {
        let face = self.place.face(b);
        let (words, least) = if b.label.is_empty() {
            (0, 0)
        } else {
            // A label too long for its button ends 8 px inside it.
            (face.run_advance(b.label) as i64, 16 * 64)
        };
        let lead = match b.lead() {
            Some((_, size)) if words > 0 => size + self.place.gap(b),
            lead => lead.map_or(0, |(_, size)| size),
        };
        let lead = i64::from(lead) << 6;
        let free = (i64::from(r.width) << 6) - lead - words;
        let pen = (i64::from(r.x) << 6) + free.max(least) / 2;
        let x = ((pen + 32) >> 6) as i32;
        s.with_clip(r, |s| {
            if let Some((name, size)) = b.lead() {
                let over = 32 * (r.height as i32 - size as i32);
                let y = r.y + ((over + b.rest + 32) >> 6);
                match name {
                    Some(name) => icon(s, name, x, y, size, mark),
                    None => spinner(s, Rect::new(x, y, size, size), ink),
                }
            }
            if !b.label.is_empty() {
                let y = face.line_from(r.y, b.rest, r.height);
                let end = r.x + r.width as i32 - 8;
                view::label_run(s, pen + lead, y, end, b.label, face, ink);
            }
        });
    }
    /// `:focus-visible`: 2 px of the quiet accent, 2 px off the control,
    /// whose own corners are `radius`.
    pub fn ring(&self, s: &mut Surface, r: Rect, radius: u32) {
        self.outline(s, r, radius, self.tones.accent_quiet);
    }
    /// [`Kit::ring`] in the accent itself, as `AuthControls` draws it.
    pub fn accent_ring(&self, s: &mut Surface, r: Rect, radius: u32) {
        self.outline(s, r, radius, BRAND);
    }
    fn outline(&self, s: &mut Surface, r: Rect, radius: u32, color: Color) {
        s.border(grown(r, 4), radius + 4, 2, color);
    }
    /// The way out of a dialog: a bare 20 px cross on a tile of 36 px, or
    /// 44 on a phone, that shows only under the pointer.
    pub fn cross(&self, s: &mut Surface, r: Rect, at: State) {
        let hot = at.hot && !at.off;
        let ink = match (at.off, hot) {
            (true, _) => wash(self.ground, self.real(DIM), 40),
            (_, true) => INK,
            _ => DIM,
        };
        let (tile, ink) = turning(s, "cross", s.spot(r), hot.then_some(OVER), ink);
        s.rounded(r, 10, tile);
        let (x, y) = (r.width as i32 - 20, r.height as i32 - 20);
        icon(s, "x", r.x + x / 2, r.y + y / 2, 20, ink);
        if at.focus {
            self.ring(s, r, 10);
        }
    }
    /// A 44 × 26 switch at `r`'s top left. One that cannot be changed looks
    /// the same, and nothing about it moves under the pointer.
    pub fn switch(&self, s: &mut Surface, r: Rect, on: bool, at: State) {
        let r = Rect::new(r.x, r.y, SWITCH.0, SWITCH.1);
        let (fill, line, knob, x) = if on {
            (BRAND, BRAND, ON_BRAND, 21)
        } else {
            (OVER, LINE, DIM, 3)
        };
        let id = s.spot(r);
        let fill = s.ease("switch fill", id, fill, FAST);
        let line = s.ease("switch line", id, line, FAST);
        let knob = s.ease("switch knob", id, knob, FAST);
        let x = s.ease("switch knob x", id, x as f32, BASE).round() as i32;
        s.rounded(r, SWITCH.1 / 2, fill);
        s.border(r, SWITCH.1 / 2, 1, line);
        s.rounded(Rect::new(r.x + x, r.y + 3, 20, 20), 10, knob);
        if at.focus {
            self.ring(s, r, SWITCH.1 / 2);
        }
    }
    /// The browser's checkbox with the accent as its colour, filling `r`.
    /// One that cannot be changed is grey whatever the accent, lets what is
    /// below through and stays so under the pointer. The words beside it keep
    /// their colour.
    pub fn check(&self, s: &mut Surface, r: Rect, on: bool, at: State) {
        if at.off {
            // As Chrome lays them: a veil, the box, then its line or the mark.
            let grey = |v, a| Color::rgba(v, v, v, a);
            let (veil, fill, line, mark) = if self.light {
                (grey(169, 51), grey(255, 153), grey(118, 77), grey(118, 77))
            } else {
                (grey(59, 51), grey(59, 153), grey(98, 255), grey(117, 255))
            };
            s.rounded(r, 2, veil);
            s.rounded(r, 2, fill);
            if on {
                s.rounded(r, 2, mark);
                stellarr_ui::icons::tick(s, r, fill);
            } else {
                s.border(r, 2, 1, line);
            }
            return;
        }
        let (fill, line) = match (self.light, at.hot) {
            (true, false) => (WHITE, rgb(118, 118, 118)),
            (true, true) => (WHITE, rgb(79, 79, 79)),
            (false, false) => (rgb(59, 59, 59), rgb(133, 133, 133)),
            (false, true) => (rgb(59, 59, 59), rgb(172, 172, 172)),
        };
        if on {
            s.rounded(r, 2, BRAND);
            stellarr_ui::icons::tick(s, r, ON_BRAND);
        } else {
            s.rounded(r, 2, fill);
            s.border(r, 2, 1, line);
        }
        if at.focus {
            self.ring(s, r, 3);
        }
    }
    /// A radio button's circle, 16 px as Chrome draws it.
    pub fn radio(&self, s: &mut Surface, r: Rect, on: bool, at: State) {
        let grey = |v| rgb(v, v, v);
        let (fill, line) = match (self.light, at.off, at.hot) {
            (true, true, _) => (WHITE, grey(214)),
            (true, _, false) => (WHITE, grey(118)),
            (true, _, true) => (WHITE, grey(79)),
            (false, true, _) => (grey(59), grey(98)),
            (false, _, false) => (grey(59), grey(133)),
            (false, _, true) => (grey(59), grey(172)),
        };
        let round = r.width / 2;
        if on {
            s.rounded(r, round, WHITE);
            s.border(r, round, 1, BRAND);
            let dot = Rect::new(r.x + 3, r.y + 3, r.width - 6, r.height - 6);
            s.rounded(dot, round - 3, BRAND);
        } else {
            s.rounded(r, round, fill);
            s.border(r, round, 1, line);
        }
        if at.focus {
            self.ring(s, r, round);
        }
    }
    /// The clock the browser draws at the end of `r`, a field for a time:
    /// white, or black in the light, in the middle of the one and a half
    /// `size`s of its words that end `pad` px from the field's edge.
    pub fn clock(&self, s: &mut Surface, r: Rect, pad: u32, size: u32) {
        let ink = if self.light { rgb(0, 0, 0) } else { WHITE };
        let from_edge = pad + (size * 3 / 2 + FIELD_CLOCK) / 2;
        let x = r.x + r.width as i32 - from_edge as i32;
        field_clock(s, x, r.y + (r.height - FIELD_CLOCK) as i32 / 2, ink);
    }
    /// The box of a text field, empty: the caller paints the text, 14 px in.
    /// `at.focus` is that it has the caret, however it got it.
    pub fn field(&self, s: &mut Surface, r: Rect, well: Well, at: State, refused: bool) {
        s.rounded(r, 10, FIELD);
        let glows = matches!(well, Well::Step | Well::Auth);
        let line = match (refused, at.focus, well) {
            (true, ..) => self.tones.danger_line,
            (_, true, Well::Joined) => self.tones.accent_quiet,
            (_, true, _) if glows => self.real(BRAND),
            (_, _, Well::Auth) if at.hot => self.tones.line_strong,
            (_, _, Well::Auth) => self.real(LINE),
            _ => self.tones.line_subtle,
        };
        if well == Well::Set {
            s.border(r, 10, 1, line);
            if at.focus {
                self.ring(s, r, 10);
            }
            return;
        }
        let spot = s.spot(r);
        let tint = if glows { FAST.calm(Calm::None) } else { FAST };
        let drawn = s.ease("field line", spot, line, tint);
        s.border(r, 10, 1, drawn);
        if well == Well::Auth {
            // With the keyboard or refused the line is 1.5 px there.
            let share = if at.focus || refused { 50 } else { 0 };
            let half = wash(self.real(FIELD), self.real(line), share);
            let half = s.ease("field half", spot, half, tint);
            let inner = Rect::new(r.x + 1, r.y + 1, r.width - 2, r.height - 2);
            s.border(inner, 9, 1, half);
        }
        if glows {
            let glow = match (well, refused, at.focus) {
                (Well::Step, true, _) => self.tones.danger_soft,
                (Well::Step, _, true) => self.soft(),
                (_, false, true) => over(self.ground, self.soft()),
                _ => Color::default(),
            };
            let glow = s.ease("field glow", spot, glow, tint);
            s.border(grown(r, 3), 13, 3, glow);
        }
    }
    /// `.sv-save`: the bar that floats at a sheet's foot while something in
    /// it is unsaved, its line warning once it holds the sheet open.
    pub fn bar(&self, s: &mut Surface, r: Rect, blocked: bool) {
        s.shadow(r, 14, 4, 14, self.tones.elev_pop);
        s.rounded(r, 14, self.tones.surface_pop);
        s.border(r, 14, 1, if blocked { self.tones.warn_line } else { LINE });
    }
    /// The track of a joined pill, `variant="pill"`; its cells come from
    /// [`cells`].
    pub fn track(&self, s: &mut Surface, r: Rect) {
        s.rounded(r, r.height / 2, FIELD);
        s.border(r, r.height / 2, 1, self.tones.line_subtle);
    }
    /// One choice of a joined pill. `own` replaces the chosen one's colours,
    /// for a choice that means yes or no.
    pub fn cell(
        &self,
        s: &mut Surface,
        r: Rect,
        label: &str,
        on: bool,
        own: Option<(Color, Color)>,
        at: State,
    ) {
        let hot = at.hot && !at.off;
        let (fill, ink) = match (on, hot, own) {
            (true, _, Some((fill, ink))) => (Some(over(self.real(FIELD), fill)), ink),
            (true, ..) | (_, true, _) => (Some(self.tones.surface_pop), INK),
            _ => (None, DIM),
        };
        let id = (s.spot(r), label);
        let fill = s.ease("cell fill", id, fill.unwrap_or_default(), FAST);
        s.rounded(r, r.height / 2, fill);
        let face = Face::new(12, 600);
        let x = r.x + (r.width as i32 - face.width(label) as i32).max(0) / 2;
        let ink = if at.off {
            wash(self.real(FIELD), self.real(ink), 50)
        } else {
            ink
        };
        let ink = s.ease("cell ink", id, ink, FAST);
        let end = r.x + r.width as i32;
        view::label_face(
            s,
            x,
            LineBox::centred(12, r.y, r.height),
            end,
            label,
            face,
            ink,
        );
        if at.focus {
            self.ring(s, r, r.height / 2);
        }
    }
}

/// The open ring that turns while something runs, filling `r`: 14 px in a
/// button. Drawing it keeps the window drawing.
pub(crate) fn spinner(s: &mut Surface, r: Rect, ink: Color) {
    const TURN: Keyframes<f32> =
        Keyframes::new(1000, Curve::Linear, 0., &[(0., 0.), (1., 360.)]).forever();
    let turn = s.play("spinner", s.spot(r), &TURN);
    s.group(Pose::REST.turned(turn), r, |s| {
        // 19 of its 24 parts wide, open from one o'clock to three.
        let inset = (r.width * 5 / 48) as i32;
        let ring = Rect::new(
            r.x + inset,
            r.y + inset,
            r.width - 2 * inset as u32,
            r.height - 2 * inset as u32,
        );
        let thick = (r.width * 3 / 48).max(1);
        let (gap, low) = (
            r.x + r.width as i32 * 7 / 10,
            r.y + r.height as i32 * 7 / 16,
        );
        let right = (r.x + r.width as i32 - gap) as u32;
        let left = Rect::new(r.x, r.y, r.width - right, r.height);
        let under = Rect::new(gap, low, right, (foot(r) - low) as u32);
        for part in [left, under] {
            s.with_clip(part, |s| s.border(ring, ring.width / 2, thick, ink));
        }
    });
}

/// `.ui-switch`.
pub(crate) const SWITCH: (u32, u32) = (44, 26);

/// Which of the web's text fields a box stands for: they differ in how they
/// show the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Well {
    /// `.set-input`: the ring around it.
    Set,
    /// `.dlg-field`, `.inv-field`: a box that holds a button beside the
    /// text, whose line turns to the quiet accent.
    Joined,
    /// The create-server steps: the line in the accent and a soft glow.
    Step,
    /// The account screens': as the steps', and its line stands out under
    /// the pointer.
    Auth,
}

/// The equal cells of a joined pill with `count` choices: 2 px inside its
/// 1 px line. A track is 32 px high, or 50 on a phone.
pub(crate) fn cells(track: Rect, count: u32) -> impl Iterator<Item = Rect> {
    let room = track.width.saturating_sub(6);
    let at = move |i: u32| track.x + 3 + (room * i / count.max(1)) as i32;
    (0..count).map(move |i| {
        Rect::new(
            at(i),
            track.y + 3,
            (at(i + 1) - at(i)) as u32,
            track.height.saturating_sub(6),
        )
    })
}

impl ChatScene {
    /// The controls of `place` on a flat `ground`.
    pub(crate) fn kit(&self, place: Place, ground: Color) -> Kit<'_> {
        let a = &self.appearance;
        Kit::of(&a.colors, &a.tones, a.light(), place, ground).on(self.screen())
    }
    pub(crate) fn screen(&self) -> Screen {
        Screen {
            touch: self.shell.coarse,
            edge: self.activity.edge(),
            fine: self.activity.fine(),
            ..Screen::of(self.geometry.w, self.geometry.h)
        }
    }
    /// `focused`, where the keyboard was used last: the web's
    /// `:focus-visible`, which a press never lights.
    pub(crate) fn keyed(&self, focused: bool) -> bool {
        focused && self.keyboard_led()
    }
}
