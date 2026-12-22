//! A menu under a control of a pane, the web's `DropdownMenu`: a list of
//! actions that takes the pointer and the keyboard while it is open. The
//! sheet keeps only which control it hangs from; what it offers is made
//! from what the sheet holds now.
use super::frame::Frame;
use super::*;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::{EASE, Keyframes, Pose};
use stellarr_ui::text::{Face, centred_in};

pub(super) struct Menu {
    /// The act of the control it hangs from.
    from: Act,
    /// How far a menu longer than its room is scrolled.
    scroll: i32,
    /// What was typed to jump to an item, and when.
    typed: (String, u64),
}
pub(super) struct Item {
    pub label: String,
    pub icon: &'static str,
    /// The icon's own colour, such as a role's.
    pub color: Option<Color>,
    /// Whether it is the one chosen, in a menu that chooses.
    pub chosen: Option<bool>,
    pub danger: bool,
    pub act: Act,
}
/// A menu at its place.
pub(super) struct Placed {
    card: Rect,
    pub items: Vec<Item>,
    scroll: i32,
    max: i32,
}
const TEXT: Face = Face::regular(14);
/// `.ui-menu-item`: 6 px over and under a line of 20.
const ITEM: i32 = 32;
/// `.ui-menu`: its edge and padding, and its distance from the control.
const PAD: i32 = 5;
const GAP: i32 = 4;
/// How long a typed beginning waits for its next letter.
const TYPING_MS: u64 = 1000;
/// `ui-pop-in`.
const POP_IN: Keyframes<Pose> =
    Keyframes::new(150, EASE, Pose::REST, &[(0., AWAY), (1., Pose::REST)]);
/// `ui-pop-out`, all of it also where the way in was cut short.
const POP_OUT: Keyframes<Pose> = Keyframes::new(150, EASE, AWAY, &[(0., Pose::REST), (1., AWAY)]);
const AWAY: Pose = Pose::faded(0.).scaled(0.95);

impl Item {
    /// Where its label starts, from the item's left: 8 px, a 16 px icon and
    /// 8 more, or the tick's 16 px box, a 15 px icon with 2 px to spare and
    /// 8 px after each.
    fn indent(&self) -> u32 {
        if self.chosen.is_some() { 57 } else { 32 }
    }
}
impl Placed {
    fn row(&self, i: usize) -> Rect {
        let c = self.card;
        let y = c.y + PAD - self.scroll + i as i32 * ITEM;
        Rect::new(c.x + PAD, y, c.width - 2 * PAD as u32, ITEM as u32)
    }
    fn at(&self, (x, y): (i32, i32)) -> Option<usize> {
        let inside = self.card.contains(x, y);
        (0..self.items.len()).find(|i| inside && self.row(*i).contains(x, y))
    }
}

impl ChatScene {
    /// Opens the menu of the control with `from`: on its first item when the
    /// keyboard asked for it.
    pub(super) fn open_sheet_menu(&mut self, from: Act) {
        self.sheet.menu = Some(Menu {
            from,
            scroll: 0,
            typed: Default::default(),
        });
        if self.sheet_menu_items().is_empty() {
            self.sheet.menu = None;
        } else {
            self.sheet.focus = self.keyed(true).then_some(Hit::Item(0));
        }
    }
    /// Closes the menu and gives the focus back to its control.
    pub(super) fn close_sheet_menu(&mut self) -> bool {
        let Some(menu) = self.sheet.menu.take() else {
            return false;
        };
        self.sheet.focus = Some(Hit::Act(menu.from));
        true
    }
    pub(super) fn sheet_menu_open(&self, from: &Act) -> bool {
        self.sheet.menu.as_ref().is_some_and(|m| m.from == *from)
    }
    fn sheet_menu_items(&self) -> Vec<Item> {
        match self.sheet.menu.as_ref().map(|m| &m.from) {
            Some(Act::RoleMenu(user)) => self.role_items(user),
            Some(Act::MemberMenu(user)) => self.member_items(user),
            _ => vec![],
        }
    }
    /// Puts the open menu under its control and in line with its end, or
    /// over it where only there is more room.
    pub(super) fn place_sheet_menu(&self, f: &mut Frame) {
        let Some(menu) = &self.sheet.menu else { return };
        let Some((from, _)) = f.rect(&Hit::Act(menu.from.clone())) else {
            return;
        };
        let items = self.sheet_menu_items();
        let widths = items.iter().map(|i| i.indent() + TEXT.width(&i.label) + 8);
        let Some(widest) = widths.max() else { return };
        let (window, tall) = (self.geometry.w as i32, self.geometry.h as i32);
        let w = (widest + 2 * PAD as u32)
            .max(128)
            .min(self.geometry.w.max(20));
        let need = items.len() as i32 * ITEM + 2 * PAD;
        let bottom = from.y + from.height as i32;
        let (under, over) = (tall - bottom - GAP, from.y - GAP);
        let above = need > under && over > under;
        let h = need.min(if above { over } else { under }).max(ITEM);
        let x = from.x + from.width as i32 - w as i32;
        let max = need - h;
        let placed = Placed {
            card: Rect::new(
                x.min(window - w as i32).max(0),
                if above {
                    from.y - GAP - h
                } else {
                    bottom + GAP
                },
                w,
                h as u32,
            ),
            items,
            scroll: menu.scroll.clamp(0, max),
            max,
        };
        for i in 0..placed.items.len() {
            f.targets.push((placed.row(i), Hit::Item(i), false));
        }
        f.menu = Some(placed);
    }
    /// Lights an item and brings it into view.
    pub(super) fn light_sheet_item(&mut self, placed: &Placed, i: usize) {
        self.sheet.focus = Some(Hit::Item(i));
        let (r, card) = (placed.row(i), placed.card);
        let past = r.y + r.height as i32 + PAD - card.y - card.height as i32;
        let short = card.y + PAD - r.y;
        if let Some(menu) = &mut self.sheet.menu {
            let to = placed.scroll + past.max(0) - short.max(0);
            menu.scroll = to.clamp(0, placed.max);
        }
    }
    /// The open menu takes every event: the sheet under it neither scrolls
    /// nor lights up, and a press outside only closes it.
    pub(super) fn sheet_menu_event(&mut self, e: &Event, f: &Frame, now_ms: u64) -> bool {
        if self.sheet.menu.is_none() {
            return false;
        }
        let Some(placed) = &f.menu else {
            // What it hung from is gone.
            self.sheet.menu = None;
            return false;
        };
        let last = placed.items.len() - 1;
        let lit = match self.sheet.focus {
            Some(Hit::Item(i)) => Some(i),
            _ => None,
        };
        let to = match e {
            Event::Move(x, y) => {
                self.pointer = Some((*x, *y));
                // The pointer and the keyboard share one light.
                self.sheet.focus = placed.at((*x, *y)).map(Hit::Item);
                None
            }
            Event::Down => {
                let on = self.pointer.and_then(|p| placed.at(p));
                self.sheet.pressed = on.map(Hit::Item);
                if !self
                    .pointer
                    .is_some_and(|(x, y)| placed.card.contains(x, y))
                {
                    self.close_sheet_menu();
                }
                None
            }
            Event::Up => {
                let began = self.sheet.pressed.take();
                if let Some(i) = self.pointer.and_then(|p| placed.at(p))
                    && began == Some(Hit::Item(i))
                {
                    self.choose_sheet_item(i);
                }
                None
            }
            Event::Scroll(by) => {
                if let Some(menu) = &mut self.sheet.menu {
                    let to = i64::from(placed.scroll).saturating_add(*by);
                    menu.scroll = to.clamp(0, i64::from(placed.max)) as i32;
                }
                None
            }
            Event::Leave | Event::Blur => {
                self.pointer = None;
                self.sheet.pressed = None;
                None
            }
            Event::Key(Key::Escape) => {
                self.close_sheet_menu();
                None
            }
            Event::Key(Key::Enter | Key::Submit) => {
                if let Some(i) = lit {
                    self.choose_sheet_item(i);
                }
                None
            }
            Event::Text(t) if t == " " => {
                if let Some(i) = lit {
                    self.choose_sheet_item(i);
                }
                None
            }
            Event::Key(Key::Down) => Some(lit.map_or(0, |i| (i + 1).min(last))),
            Event::Key(Key::Up) => Some(lit.map_or(last, |i| i.saturating_sub(1))),
            Event::Key(Key::Home) => Some(0),
            Event::Key(Key::End) => Some(last),
            Event::Text(t) => self.typed_sheet_item(t, &placed.items, lit, now_ms),
            _ => None,
        };
        if let Some(i) = to {
            self.light_sheet_item(placed, i);
        }
        true
    }
    /// The item that begins with what was typed, from after the lit one, so
    /// that one letter again walks on.
    fn typed_sheet_item(
        &mut self,
        text: &str,
        items: &[Item],
        lit: Option<usize>,
        now_ms: u64,
    ) -> Option<usize> {
        let (prefix, since) = &mut self.sheet.menu.as_mut()?.typed;
        if now_ms.saturating_sub(*since) > TYPING_MS {
            prefix.clear();
        }
        prefix.push_str(&text.to_lowercase());
        *since = now_ms;
        let from = lit.map_or(0, |i| i + 1);
        (0..items.len())
            .map(|i| (from + i) % items.len())
            .find(|i| items[*i].label.to_lowercase().starts_with(prefix.as_str()))
    }
    pub(super) fn choose_sheet_item(&mut self, i: usize) {
        let mut items = self.sheet_menu_items();
        // First, so that what the item opens gives the focus back to the
        // control.
        self.close_sheet_menu();
        if i < items.len() {
            let item = items.swap_remove(i);
            // The one chosen already changes nothing.
            if item.chosen != Some(true) {
                self.sheet_act(item.act);
            }
        }
    }
    /// Asked for every frame of the sheet: a menu that was closed leaves as
    /// it was drawn last.
    pub(super) fn draw_sheet_menu(&self, s: &mut Surface, f: &Frame) {
        let menu = f.menu.as_ref().zip(self.sheet.menu.as_ref());
        let at = menu.map(|(menu, open)| (menu.card, format!("{:?}", open.from)));
        let Some(((card, from), open)) = s.linger("sheet.menu", (), at, POP_OUT.ms) else {
            return;
        };
        let way = if open { &POP_IN } else { &POP_OUT };
        let pose = s.play("sheet.menu.pop", (from, open), way);
        s.group(pose, card, |s| {
            s.again("sheet.menu", (), open, |s| {
                if let Some((menu, _)) = menu {
                    self.paint_sheet_menu_card(s, menu)
                }
            })
        });
    }
    fn paint_sheet_menu_card(&self, s: &mut Surface, menu: &Placed) {
        let tones = &self.appearance.tones;
        let card = menu.card;
        s.shadow(card, 10, 4, 14, tones.elev_pop);
        s.rounded(card, 10, tones.surface_pop);
        s.border(card, 10, 1, LINE);
        let inner = Rect::new(card.x, card.y + 1, card.width, card.height - 2);
        s.with_clip(inner, |s| {
            for (i, item) in menu.items.iter().enumerate() {
                let r = menu.row(i);
                if self.sheet.focus == Some(Hit::Item(i)) {
                    let back = if item.danger { tones.danger_soft } else { OVER };
                    s.rounded(r, 6, back);
                }
                let ink = if item.danger { RED } else { INK };
                if let Some(chosen) = item.chosen {
                    if chosen {
                        icon(s, "tick", r.x + 8, r.y + 9, 14, LILAC);
                    }
                    let color = item.color.unwrap_or(DIM);
                    icon(s, item.icon, r.x + 32, r.y + 8, 15, color);
                } else {
                    icon(s, item.icon, r.x + 8, r.y + 8, 16, ink);
                }
                // Its line of 1.25 / .875 is a hair under 20 px.
                let y = r.y + centred_in(14, 1998, r.height);
                let room = r.width.saturating_sub(item.indent() + 8);
                let label = crate::shell::ellipsize_face(&item.label, TEXT, room);
                TEXT.draw(s, r.x + item.indent() as i32, y, &label, ink);
            }
        });
    }
}

#[cfg(test)]
mod tests;
