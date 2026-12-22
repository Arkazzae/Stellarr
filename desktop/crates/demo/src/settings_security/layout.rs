//! One list of pieces per frame, used both to paint and to find what the
//! pointer or keyboard is on, so the two can never disagree.
use super::*;
use crate::controls::{Button, Kit, Look, Place, State, Well};
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::FAST;
use stellarr_ui::text::Face;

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
    /// The shared control it is; none for a card.
    pub fn button(self, label: &str, small: bool) -> Option<Button<'_>> {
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
        Some(if small { b.small() } else { b })
    }
    /// How wide it is in `place`.
    pub fn width(self, label: &str, place: Place, small: bool) -> u32 {
        self.button(label, small).map_or(0, |b| place.width(&b))
    }
}
#[derive(Clone)]
pub(crate) enum Piece {
    Text(i32, i32, String, Face, Color),
    Icon(&'static str, i32, i32, u32, Color),
    Button(Seat, Target, String, Tone),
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
            Piece::Button(r, t, ..) => Some((r.at, *t)),
            Piece::Field(r, t, _) => Some((*r, *t)),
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
            Piece::Button(Seat { at: r, rest }, target, label, t) => {
                match t.button(label, target.small()) {
                    Some(b) => kit.button(s, *r, &Button { rest: *rest, ..b }, keyed),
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
                }
            }
            Piece::Field(r, target, _) => {
                kit.field(s, *r, Well::Set, state, a.refused(*target));
                if let Some((words, entry)) = a.entry(*target, *r) {
                    self.paint_entry(s, words, &entry, focused)
                }
            }
        }
    }
}
