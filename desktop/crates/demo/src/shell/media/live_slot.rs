//! What the call says of the activity on its channel while you are not
//! inside it, as the web's `CallStage` and `ActivitySlot`: the bar offers one
//! press into it where the way to the list stands otherwise, a join that
//! failed is said over that slot, and one that ended over the stage.
//! `chat_ops::activities::call` keeps all three.
use super::*;
use stellarr_client::voice::Controller;
use stellarr_ui::text::Face;

/// `room-view`: this wide and narrower, the slot is the icon alone.
const ICON_ONLY: u32 = 560;
/// `.vc-act-ico`.
const ICON: u32 = 26;
/// `.vc-act-sep` with its margins, before the button.
const SEPARATOR: u32 = 7;
const WORD: Face = Face::new(13, 600);
/// `.act-ended`'s words, in its lines of 20.8 px.
const ENDED: Face = Face::new(13, 400);
const ENDED_LINE: u32 = 2080;
/// The same of `.vc-act-error`, in lines of 16.8.
const REFUSED: Face = Face::new(12, 400);
const REFUSED_LINE: u32 = 1680;

/// Words on a card, their lines laid from its padding down.
struct Said {
    card: Rect,
    lines: Vec<String>,
}
/// `count` lines of `line` hundredths of a pixel.
fn tall(count: usize, line: u32) -> u32 {
    (count as u32 * line).div_ceil(100)
}
fn paint_lines(s: &mut Surface, said: &Said, pad: (i32, i32), face: Face, line: u32, ink: Color) {
    for (i, words) in said.lines.iter().enumerate() {
        let y = said.card.y + pad.1 + (i as u32 * line / 100) as i32;
        let at = face.line_in(line, y, line.div_ceil(100));
        face.draw(s, said.card.x + pad.0, at, words, ink);
    }
}

impl ChatScene {
    /// How much of the bar the way into the call's activity takes: the line
    /// before it and its button. None while it is the way to the list.
    pub(super) fn stage_join_width(&self, r: Rect) -> Option<(u32, u32)> {
        self.live_activity()?;
        if r.width <= ICON_ONLY {
            return Some((0, 44));
        }
        Some((
            SEPARATOR,
            7 + ICON + 9 + WORD.width(self.stage_join_word()?) + 11,
        ))
    }
    /// The slot's word.
    fn stage_join_word(&self) -> Option<&'static str> {
        let live = self.live_activity()?;
        Some(if live.full {
            web!("activities.full")
        } else if live.joining {
            web!("activities.joining")
        } else {
            web!("activities.join")
        })
    }
    /// The slot's name for a screen reader and what the pointer is told, as
    /// the web's `aria-label` and `title`.
    pub(super) fn stage_join_names(&self) -> Option<(String, String)> {
        let live = self.live_activity()?;
        if live.full {
            let (count, seats) = (live.inside.to_string(), live.seats.unwrap_or(0).to_string());
            let words = language::filled(
                web_form!("activities.fullDetail"),
                &[("count", &count), ("seats", &seats)],
            );
            return Some((words.clone(), words));
        }
        let title = language::filled(web_form!("activities.joinNamed"), &[("name", live.name)]);
        Some(if live.joining {
            (web!("activities.joining").into(), title)
        } else {
            (title.clone(), title)
        })
    }
    /// The slot in its place in the bar, the pointer on it or not.
    pub(super) fn paint_stage_join(&self, s: &mut Surface, b: Rect, hot: bool) {
        let (Some(live), Some(word)) = (self.live_activity(), self.stage_join_word()) else {
            return;
        };
        let y = b.y + (b.height - ICON) as i32 / 2;
        super::bar::ground(s, Tune(26, true), b, hot.then_some(OVER));
        let alone = b.width <= 44;
        let x = b.x
            + if alone {
                (b.width as i32 - ICON as i32) / 2
            } else {
                7
            };
        self.activity_mark(s, live.install, live.name, x, y, ICON);
        s.border(
            Rect::new(x, y, ICON, ICON),
            7,
            1,
            self.appearance.tones.line_subtle,
        );
        if alone {
            return;
        }
        let line = Rect::new(b.x - 4, b.y + (b.height as i32 - 20) / 2, 1, 20);
        s.fill(line, LINE);
        let ink = if live.full { DIM } else { INK };
        WORD.draw(s, x + ICON as i32 + 9, WORD.line(b.y, b.height), word, ink);
    }
    /// Why the last join failed, over the slot until its time is over.
    fn stage_join_refused(&self, slot: Rect, r: Rect) -> Option<Said> {
        let words = self.live_activity_error()?;
        let inner = 240u32.min(r.width.saturating_sub(16)).checked_sub(22)?;
        let lines: Vec<String> = REFUSED.wrap(words, inner).map(str::to_owned).collect();
        let wide = lines.iter().map(|l| REFUSED.width(l)).max().unwrap_or(0) + 22;
        let height = tall(lines.len(), REFUSED_LINE) + 18;
        let x = slot.x + (slot.width as i32 - wide as i32) / 2;
        let most = r.x + r.width as i32 - 8 - wide as i32;
        Some(Said {
            card: Rect::new(
                x.min(most).max(r.x + 8),
                slot.y - 12 - height as i32,
                wide,
                height,
            ),
            lines,
        })
    }
    /// The card over the slot, over the tiles too.
    pub(super) fn paint_stage_refused(&self, s: &mut Surface, slot: Rect, r: Rect) {
        // Over the slot with the line before it.
        let before = if slot.width <= 44 { 0 } else { SEPARATOR };
        let whole = Rect::new(
            slot.x - before as i32,
            slot.y,
            slot.width + before,
            slot.height,
        );
        let Some(said) = self.stage_join_refused(whole, r) else {
            return;
        };
        s.shadow(said.card, 10, 34, 90, self.appearance.tones.elev_modal);
        s.rounded(said.card, 10, PANEL);
        s.border(said.card, 10, 1, LINE);
        paint_lines(s, &said, (11, 9), REFUSED, REFUSED_LINE, RED);
    }
    /// The line that the call's activity ended, under the call's problem and
    /// over the stage.
    fn stage_ended(&self, v: &Controller) -> Option<Said> {
        let words = self.call_activity_ended()?;
        let r = self.stage_rect();
        let wide = r.width.checked_sub(40).filter(|w| *w > 40)?;
        let lines: Vec<String> = ENDED.wrap(words, wide - 24).map(str::to_owned).collect();
        let top = r.y + self.problem_inset(v) as i32 + 12;
        let height = tall(lines.len(), ENDED_LINE) + 16;
        Some(Said {
            card: Rect::new(r.x + 20, top, wide, height),
            lines,
        })
    }
    /// How far down the stage begins, under what is said over it.
    pub(super) fn stage_inset(&self, v: &Controller) -> u32 {
        self.stage_ended(v).map_or_else(
            || self.problem_inset(v),
            |said| said.below(self.stage_rect()),
        )
    }
    pub(super) fn paint_stage_ended(&self, s: &mut Surface, v: &Controller) {
        if let Some(said) = self.stage_ended(v) {
            s.rounded(said.card, 10, FIELD);
            paint_lines(s, &said, (12, 8), ENDED, ENDED_LINE, BODY);
        }
    }
}
impl Said {
    fn below(&self, r: Rect) -> u32 {
        (self.card.y - r.y) as u32 + self.card.height
    }
}
