//! One list of pieces per frame, used both to paint and to find what the
//! pointer or keyboard is on, so the two can never disagree.
use super::*;
use crate::controls::{Button, Kit, Look, Place, State, Well};
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::FAST;
use stellarr_ui::text::{Face, in_input};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tone {
    Primary,
    Plain,
    Quiet,
    /// A plain button with an icon before its words.
    With(&'static str),
    /// `.sec-way`: a card that is a button, its words laid on it.
    Card,
}
impl Tone {
    /// The shared control it is, at the size of its height; none for a card.
    pub fn button(self, label: &str, height: u32) -> Option<Button<'_>> {
        let look = match self {
            Tone::Primary => Look::Primary,
            Tone::Plain | Tone::With(_) => Look::Plain,
            Tone::Quiet => Look::Quiet,
            Tone::Card => return None,
        };
        let mut b = Button::new(look, label);
        if let Tone::With(name) = self {
            b = b.icon(name, 15);
        }
        Some(if height < 36 { b.small() } else { b })
    }
    /// How wide it is in `place` at that height.
    pub fn width(self, label: &str, place: Place, height: u32) -> u32 {
        self.button(label, height).map_or(0, |b| place.width(&b))
    }
}
#[derive(Clone)]
pub(crate) enum Piece {
    Text(i32, i32, String, Face, Color),
    Icon(&'static str, i32, i32, u32, Color),
    Button(Rect, Target, String, Tone),
    Field(Rect, Target, String),
    /// Words for a screen reader that are not drawn as one: see [`Said`].
    Said(Said, String),
}
/// What a [`Piece::Said`] tells a screen reader.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Said {
    /// The row a control acts on, such as the method a button removes, or
    /// what a card says beyond its name. Read only when it holds nothing
    /// like an address.
    About(Target),
    /// What a control is read out as when its words alone do not say it,
    /// like the web's label on a row's button.
    Name(Target),
}
impl Piece {
    pub fn target(&self) -> Option<(Rect, Target)> {
        match self {
            Piece::Button(r, t, ..) | Piece::Field(r, t, _) => Some((*r, *t)),
            _ => None,
        }
    }
}

/// The web's `formatShortDate`, "1.12.2026", as every security list
/// writes its dates.
pub(super) fn date(value: &str) -> String {
    stellarr_client::chat_ops::agenda::clock::short_date(value)
}

impl ChatScene {
    /// One piece; `state` comes from the settings sheet, which holds the
    /// keyboard and the pointer.
    pub(super) fn paint_piece(&self, s: &mut Surface, kit: &Kit, piece: &Piece, state: State) {
        let focused = state.focus;
        let keyed = State {
            focus: self.keyed(focused),
            ..state
        };
        let a = &self.account;
        match piece {
            Piece::Said(..) => {}
            Piece::Text(x, y, text, face, color) => face.draw(s, *x, *y, text, *color),
            Piece::Icon(name, x, y, size, color) => icon(s, name, *x, *y, *size, *color),
            Piece::Button(r, target, label, t) => match t.button(label, r.height) {
                Some(b) => kit.button(s, *r, &b, keyed),
                None => {
                    let (fill, line) = if state.hot && !state.off {
                        (SOFT, BRAND)
                    } else {
                        (ROOM, self.appearance.tones.line_subtle)
                    };
                    let id = target.id();
                    let fill = s.ease("way fill", id, fill, FAST);
                    let line = s.ease("way line", id, line, FAST);
                    s.rounded(*r, 10, fill);
                    s.border(*r, 10, 1, line);
                    if keyed.focus {
                        kit.ring(s, *r, 10);
                    }
                }
            },
            Piece::Field(r, target, _) => {
                kit.field(s, *r, Well::Set, state, a.refused(*target));
                let Some((draft, masked)) = a.draft(*target) else {
                    return;
                };
                let inner = Rect::new(r.x + 14, r.y, r.width.saturating_sub(28), r.height);
                s.with_clip(inner, |s| {
                    // The web's fields set 14/400, and 16 on a phone.
                    let size = if r.height > 46 { 16 } else { 14 };
                    let face = Face::new(size, 400);
                    let ty = r.y + in_input(size, r.height);
                    let shown;
                    let (body, at) = if masked {
                        shown = "•".repeat(draft.body.chars().count());
                        let at = draft.body[..draft.caret].chars().count() * '•'.len_utf8();
                        (shown.as_str(), at)
                    } else {
                        (draft.body.as_str(), draft.caret)
                    };
                    let caret = face.caret_x(body, at);
                    let start =
                        inner.x - caret.saturating_sub(inner.width.saturating_sub(4)) as i32;
                    if focused && draft.anchor.is_some() {
                        s.fill(Rect::new(inner.x, ty, inner.width, size + 4), BRAND)
                    }
                    face.draw(s, start, ty, body, INK);
                    if focused {
                        s.fill(Rect::new(start + caret as i32, ty, 1, size + 4), INK)
                    }
                });
            }
        }
    }
}
