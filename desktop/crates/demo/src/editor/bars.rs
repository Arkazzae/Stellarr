//! The scrollbars of a field that does not show all of its words: the one at
//! its side and, under code, the one along its foot. A press takes the thumb
//! and a drag from there scrolls; a press past it turns a page. Neither
//! touches the caret or what is selected.
use super::*;
use crate::shell::Bar;

/// What a press on a field's bars took hold of.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Held {
    /// The thumb of the bar at the side or, `across`, along the foot, and how
    /// far into it.
    Thumb { across: bool, grab: i32 },
    /// A bar beside its thumb, so far along it, as it was then: the page
    /// turns, and a drag from there does nothing.
    Track { bar: Bar, across: bool, along: i32 },
}
/// A bar under the pointer: the one along the foot or not, and whether that
/// is its thumb.
pub(crate) type Pointed = (bool, bool);

/// A point as the bar along the foot has it, which is one at the side with
/// right and down swapped.
fn turned(across: bool, (x, y): (i32, i32)) -> (i32, i32) {
    if across { (y, x) } else { (x, y) }
}

impl Lines {
    /// The bar at the side of the field in `r` or, `across`, the one along
    /// its foot with right and down swapped. None where all shows that way.
    pub(super) fn bar(&self, r: Rect, across: bool) -> Option<Bar> {
        let (room, port) = self.port;
        let (view, tall, at) = if across {
            let view = Rect::new(r.y, r.x, r.height, room.max(0) as u32);
            (view, self.wide, self.aside)
        } else {
            // The grip in the corner takes the bar's end.
            let grip = if self.hand.side > 0 { BAR as i32 } else { 0 };
            let view = Rect::new(r.x, r.y, r.width, (port - grip).max(0) as u32);
            (view, self.high - grip, self.scroll)
        };
        let bar = Bar { view, tall, at };
        if self.hand.one { None } else { bar.over() }
    }
}
impl Draft {
    /// The bar of the field in `r` at a point.
    pub(super) fn bar_at(&self, r: Rect, hand: Hand, at: (i32, i32)) -> Option<Pointed> {
        let edge = BAR as i32;
        let (right, foot) = (r.x + r.width as i32, r.y + r.height as i32);
        if hand.one || !r.contains(at.0, at.1) || at.0 < right - edge && at.1 < foot - edge {
            return None;
        }
        let l = self.layout(r, hand);
        [true, false].into_iter().find_map(|across| {
            let bar = l.bar(r, across)?;
            let (x, y) = turned(across, at);
            let on = bar.track().contains(x, y);
            on.then(|| (across, bar.thumb().contains(x, y)))
        })
    }
    /// A press at `at` in the field in `r`, or a `drag` from the last one,
    /// that is for its bars. False for one that is for its words.
    pub(super) fn pull(&mut self, r: Rect, hand: Hand, at: (i32, i32), drag: bool) -> bool {
        if drag {
            if let Some(Held::Thumb { across, grab }) = self.view.held
                && let Some(bar) = self.layout(r, hand).bar(r, across)
            {
                self.view
                    .put(across, bar.under(turned(across, at).1 - grab))
            }
            return self.view.held.is_some();
        }
        self.view.held = None;
        let Some((across, on_thumb)) = self.bar_at(r, hand, at) else {
            return false;
        };
        let Some(bar) = self.layout(r, hand).bar(r, across) else {
            return false;
        };
        let along = turned(across, at).1;
        self.view.held = Some(if on_thumb {
            let grab = along - bar.thumb().y;
            Held::Thumb { across, grab }
        } else {
            self.view.put(across, bar.paged(along));
            Held::Track { bar, across, along }
        });
        true
    }
    /// The button went up.
    pub(crate) fn let_go(&mut self) {
        self.view.held = None
    }
}

/// The bar of a field that is written in which the pointer has: the field's
/// box, which bar, and whether the thumb is held.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct FieldBar {
    field: Rect,
    at: Pointed,
    held: bool,
}

/// A field with its place, how its words are set, and the pointer.
pub(crate) type Written<'a> = (Rect, Hand, &'a Draft, Option<(i32, i32)>);

impl ChatScene {
    /// The fields a message is written or rewritten in that are on screen,
    /// or the one of a sheet, each with where the pointer is for it.
    fn message_fields(&self) -> Vec<Written<'_>> {
        let w = self.geometry.w;
        if self.in_popout() {
            return vec![];
        }
        // A sheet's lies over all the others.
        if let Some(field) = self.agenda_words() {
            return vec![field];
        }
        if self.direct_in_front() {
            let field = self.dm_words();
            let field = field.map(|(r, hand)| (r, hand, self.talk_draft(), self.pointer));
            return field.into_iter().collect();
        }
        let over = self.panel.pointed();
        let thread = self.thread_draft().map(|draft| {
            let r = self.thread_box(self.thread_rect()).text;
            (r, self.draft_hand(draft, w), draft, over)
        });
        let draft = &self.room().draft;
        let own = (
            self.geometry.text,
            self.draft_hand(draft, w),
            draft,
            self.pointer,
        );
        let rewritten = [
            self.thread_edit_open().map(|edit| (edit, over)),
            self.inline_edit_open().map(|edit| (edit, self.pointer)),
        ];
        let rewritten = rewritten.into_iter().flatten();
        let rewritten = rewritten.map(|((r, edit), at)| (r, edit.hand(), &edit.draft, at));
        thread.into_iter().chain([own]).chain(rewritten).collect()
    }
    /// The bar under the pointer in one of them, or the one whose thumb is
    /// held.
    fn field_bar(&self) -> Option<FieldBar> {
        let fields = self.message_fields();
        let held = |draft: &Draft| match draft.view.held {
            Some(Held::Thumb { across, .. }) => Some((across, true)),
            _ => None,
        };
        let mut all = fields.iter();
        let one = all.clone().find_map(|&(field, _, draft, _)| {
            let (at, held) = (held(draft)?, true);
            Some(FieldBar { field, at, held })
        });
        one.or_else(|| {
            all.find_map(|&(field, hand, draft, at)| {
                let (at, held) = (draft.bar_at(field, hand, at?)?, false);
                Some(FieldBar { field, at, held })
            })
        })
    }
    /// The same where nothing lies over the field, which has the cursor
    /// `over` its words.
    pub(crate) fn lit_field_bar(&self, over: Cursor) -> Option<FieldBar> {
        self.field_bar()
            .filter(|bar| bar.held || over == Cursor::Text)
    }
    /// The field of the open sheet, while the pointer is on the corner that
    /// sizes it.
    pub(crate) fn over_words_corner(&self) -> Option<Rect> {
        let (r, hand, draft, at) = self.agenda_words()?;
        let at = at.filter(|&at| Stretch::corner(r, at))?;
        // With the line round it.
        let field = Rect::new(r.x - 1, r.y - 1, r.width + 2, r.height + 2);
        draft.bar_at(r, hand, at).is_none().then_some(field)
    }
    /// The bar of one of them whose page a press beside the thumb turned:
    /// as it was, whether it is along the foot, and where the press was.
    pub(crate) fn field_track(&self) -> Option<(Bar, bool, i32)> {
        let fields = self.message_fields().into_iter();
        let mut held = fields.map(|(_, _, draft, _)| draft.view.held);
        held.find_map(|held| match held {
            Some(Held::Track { bar, across, along }) => Some((bar, across, along)),
            _ => None,
        })
    }
    /// The press goes on: scrolls that field.
    pub(crate) fn turn_field(&self, across: bool, to: i32) {
        let track = |draft: &Draft| matches!(draft.view.held, Some(Held::Track { .. }));
        if let Some((_, _, draft, _)) = self.message_fields().iter().find(|f| track(f.2)) {
            draft.view.put(across, to)
        }
    }
    /// The button went up, or the window lost the pointer.
    pub(crate) fn field_bar_let_go(&mut self) {
        self.rooms[self.active].draft.let_go();
        self.social.field.let_go();
        self.agenda_let_go();
        if let Some((room, root)) = self.panel.thread_place()
            && self.threads.has_draft(room, root)
        {
            self.threads.draft_mut(room, root).let_go()
        }
        let rows = self.rooms[self.active].messages.iter_mut();
        for edit in rows.filter_map(|row| row.edit.as_mut()) {
            edit.draft.let_go()
        }
        self.thread_edit_let_go()
    }
    /// The marks in the bars of the field in `r`, brighter under the pointer.
    pub(super) fn paint_field_bars(&self, s: &mut Surface, r: Rect, l: &Lines) {
        for across in [false, true] {
            let Some(bar) = l.bar(r, across) else {
                continue;
            };
            let lit = self.lit_field_bar(self.cursor_over());
            let lit = lit.is_some_and(|lit| lit.field == r && lit.at == (across, true));
            let mark = bar.mark();
            let mark = if across {
                Rect::new(mark.y, mark.x, mark.height, mark.width)
            } else {
                mark
            };
            let tones = &self.appearance.tones;
            s.fill(mark, if lit { tones.line_strong } else { LINE })
        }
        if l.hand.side > 0 {
            paint_grip(s, r, l.bar(r, false).is_some())
        }
    }
}
/// Chrome's mark on a field that can be dragged higher: two slanting lines,
/// each dark with a light one along it, 3 px from the field's corner `r`. A
/// bar at its side leaves the long one less room.
pub(crate) fn paint_grip(s: &mut Surface, r: Rect, barred: bool) {
    const DARK: Color = Color::rgba(0, 0, 0, 153);
    const LIGHT: Color = Color::rgba(255, 255, 255, 153);
    let (right, foot) = (r.x + r.width as i32, r.y + r.height as i32);
    let mut dot = |x: i32, y: i32, c| s.fill(Rect::new(right - x, foot - y, 1, 1), c);
    for long in [if barred { 6 } else { 7 }, 3] {
        for i in 0..long {
            dot(3 + i, long + 2 - i, DARK);
            if i + 1 < long {
                dot(3 + i, long + 1 - i, LIGHT);
            }
        }
    }
}

/// The side of the corner such a field is dragged by.
const CORNER: i32 = 15;

/// How high a field is made by dragging its corner, as `resize: vertical`
/// lets one on the web.
#[derive(Default)]
pub(crate) struct Stretch {
    tall: Option<i32>,
    /// While the corner is held, where it was taken and how high the field was
    /// then.
    held: Option<(i32, i32)>,
}
impl Stretch {
    /// Whether a point is on the corner of the field in `r`.
    pub(crate) fn corner(r: Rect, (x, y): (i32, i32)) -> bool {
        let (right, foot) = (r.x + r.width as i32, r.y + r.height as i32);
        (right - CORNER..right).contains(&x) && (foot - CORNER..foot).contains(&y)
    }
    /// How high it was dragged, if it was.
    pub(crate) fn tall(&self) -> Option<i32> {
        self.tall
    }
    pub(crate) fn held(&self) -> bool {
        self.held.is_some()
    }
    /// Takes a press at `at` on the corner of a `field` and what follows until
    /// it is let go, no lower than `least` and no higher than `most`. False
    /// for what is for others.
    pub(crate) fn hear(
        &mut self,
        event: &Event,
        at: Option<(i32, i32)>,
        field: Option<Rect>,
        (least, most): (i32, i32),
    ) -> bool {
        if matches!(event, Event::Down)
            && let (Some(field), Some(at)) = (field, at)
            && Self::corner(field, at)
        {
            self.held = Some((at.1, field.height as i32));
            return true;
        }
        let Some((from, tall)) = self.held else {
            return false;
        };
        match *event {
            Event::Move(_, y) => self.tall = Some((tall + y - from).clamp(least, most)),
            Event::Up => self.held = None,
            Event::Blur => {
                self.held = None;
                return false;
            }
            _ => return false,
        }
        true
    }
}

#[test]
fn a_thumb_is_dragged_and_a_press_past_it_turns_a_page() {
    let mut draft = Draft::kept(&"wiersz\n".repeat(30));
    let mut clicks = Clicks::default();
    draft.jump(0, false);
    let (r, hand) = (Rect::new(100, 20, 200, 110), Hand::PLAIN);
    let bar = |draft: &Draft| draft.layout(r, hand).bar(r, false).unwrap();
    let (was, x) = (bar(&draft), r.x + 196);
    let y = was.thumb().y + 2;
    draft.point(&mut clicks, (r, hand), (x, y), false);
    assert_eq!(bar(&draft).at, 0);
    // The drag may leave the bar to the side.
    draft.point(&mut clicks, (r, hand), (0, y + 30), true);
    let at = bar(&draft).at;
    assert!(at > 0 && at == was.under(was.thumb().y + 30));
    draft.let_go();
    draft.point(&mut clicks, (r, hand), (x, r.y + 109), false);
    let paged = bar(&draft).at;
    assert_eq!(paged, at + 110 * 7 / 8);
    draft.point(&mut clicks, (r, hand), (x, r.y), true);
    assert_eq!(bar(&draft).at, paged, "a drag beside the thumb");
    assert!(draft.caret == 0 && draft.selection().is_empty());
    // A press beside the bar is for the words.
    draft.point(&mut clicks, (r, hand), (r.x + 2, r.y + 50), false);
    assert!(draft.caret > 0);

    // The bar along the foot of code goes aside.
    let mut code = Draft::put_back(&"0".repeat(90), Some(""));
    code.jump(0, false);
    let hand = Hand::PLAIN.source(&code, false);
    let foot = r.y + r.height as i32 - 3;
    code.point(&mut clicks, (r, hand), (r.x + 2, foot), false);
    code.point(&mut clicks, (r, hand), (r.x + 60, foot), true);
    assert!(code.layout(r, hand).aside > 0 && code.selection().is_empty());
}
