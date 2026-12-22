//! A friend's row menu, the web's `.fr-pop` on an `AnchoredCard`: beside its
//! button, following it while the list scrolls. It is no modal: a press
//! beside it closes it and still reaches what it lands on.
use super::*;

const WIDTH: i32 = 200;
/// Between the button and the card, and the least the card leaves to the
/// edge of the window.
const GAP: i32 = 8;
const EDGE: i32 = 12;

/// Where the web's `AnchoredCard` stands: beside a narrow control with their
/// tops in line, to its right where the card fits and else to its left;
/// under or over it where neither does.
pub(crate) fn anchored(anchor: Rect, (cw, ch): (i32, i32), (w, h): (i32, i32)) -> (i32, i32) {
    let right = anchor.x + anchor.width as i32 + GAP;
    let left = anchor.x - GAP - cw;
    let (x, y) = if right + cw <= w - EDGE {
        (right, anchor.y)
    } else if left >= EDGE {
        (left, anchor.y)
    } else {
        let below = anchor.y + anchor.height as i32 + GAP;
        let above = anchor.y - GAP - ch;
        let (under, over) = (h - EDGE - below, anchor.y - GAP - EDGE);
        let y = if under >= ch || under >= over {
            below
        } else {
            above
        };
        (anchor.x, y)
    };
    (
        x.min(w - EDGE - cw).max(EDGE),
        y.min(h - EDGE - ch).max(EDGE),
    )
}

impl ChatScene {
    fn menu_items(&self, id: &str) -> Vec<(Button, &'static str)> {
        let mut items = Vec::new();
        if self.phone() {
            items.push((Button::CallPerson(id.into()), web!("common.call")));
        }
        items.push((
            Button::Ask(Op::Remove(id.into())),
            web!("common.removeFriend"),
        ));
        items.push((Button::Ask(Op::Block(id.into())), web!("common.block")));
        items
    }
    fn menu_item_height(&self) -> i32 {
        if self.phone() { 44 } else { 32 }
    }
    /// The open menu's card. None once its button has scrolled out of view.
    pub(in crate::social) fn menu_card(&self) -> Option<Rect> {
        let id = self.social.friends.menu.as_ref()?;
        let anchor = self.page_place(&Button::Menu(id.clone()))?;
        anchor.intersection(self.page_view())?;
        let height = 8 + self.menu_item_height() * self.menu_items(id).len() as i32;
        let window = (self.geometry.w as i32, self.geometry.h as i32);
        let (x, y) = anchored(anchor, (WIDTH, height), window);
        Some(Rect::new(x, y, WIDTH as u32, height as u32))
    }
    pub(in crate::social) fn menu_controls(&self, out: &mut Controls) {
        let (Some(id), Some(card)) = (&self.social.friends.menu, self.menu_card()) else {
            return;
        };
        let item = self.menu_item_height();
        for (i, (b, t)) in self.menu_items(id).into_iter().enumerate() {
            let y = card.y + 4 + item * i as i32;
            out.push((b, Rect::new(card.x + 4, y, card.width - 8, item as u32), t));
        }
        out.push((Button::Card, card, ""));
    }
    pub(in crate::social) fn draw_menu(&self, s: &mut Surface) {
        /// `viewIn`, as every card beside its anchor. It closes at once.
        const IN: Keyframes<Pose> = Keyframes::new(
            BASE.ms,
            STANDARD,
            Pose::REST,
            &[(0., Pose::faded(0.).moved(0., 6.)), (1., Pose::REST)],
        );
        let Some(card) = self.menu_card() else {
            return;
        };
        let pose = s.play("friends.menu.in", &self.social.friends.menu, &IN);
        s.group(pose, card, |s| self.menu_parts(s, card));
    }
    fn menu_parts(&self, s: &mut Surface, card: Rect) {
        let p = &self.social;
        let tones = &self.appearance.tones;
        s.shadow(card, 14, 8, 24, tones.elev_drawer);
        s.rounded(card, 14, PANEL);
        let mut items = Controls::new();
        self.menu_controls(&mut items);
        for (b, r, t) in &items {
            if *b == Button::Card {
                continue;
            }
            let danger = matches!(b, Button::Ask(Op::Block(_)));
            let (wash, lit) = if danger {
                (tones.danger_soft, RED)
            } else {
                (OVER, INK)
            };
            let level = glow(s, "friends.menu", r.y - card.y, p.hover.as_ref() == Some(b));
            self.rail_wash(s, *r, 6, wash, level);
            let ink = self.rail_lit(BODY, lit, level);
            let mut x = r.x + 8;
            if matches!(b, Button::CallPerson(_)) {
                icon(s, "phone", x, r.y + (r.height as i32 - 15) / 2, 15, ink);
                x += 23;
            }
            // The rows stand 0.4 px over the whole ones they are drawn on, and
            // the menu with them.
            let y = LineBox::below(13, 2080, r.y, 50 * r.height as i32 - 1080);
            label(s, x, y, r.x + r.width as i32 - 8, t, 13, ink);
            if p.home.focus.as_ref() == Some(b) {
                self.rail_ring(s, *r, 6, 2, false)
            }
        }
    }
    /// A press while the menu is open. Beside it the menu closes and what
    /// lies under the pointer takes the press; its own button only closes
    /// it, which is all there is to that press: false.
    pub(in crate::social) fn menu_pressed(&mut self) -> bool {
        let at = self.social.home.mouse;
        let inside = |card: Rect| at.is_some_and(|(x, y)| card.contains(x, y));
        if self.menu_card().is_some_and(inside) {
            return true;
        }
        let own = self.social.friends.menu.take().map(Button::Menu);
        self.social.hover = self.under_pointer();
        own.is_none() || self.social.hover != own
    }
}
