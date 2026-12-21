//! The picture's menu, after the web's `MediaMenu`: copy it, copy its
//! address, save it, open it in the browser. A right press anywhere on the
//! stage raises it, or the menu key.
use super::*;
use crate::accessibility::{Snapshot, Target};
use accesskit::{Node, Role};
use stellarr_ui::motion::{FAST, Keyframes, Pose, STANDARD};
use stellarr_ui::text::centred;

/// `ctxIn`.
const RISE: Keyframes<Pose> = Keyframes::new(
    110,
    STANDARD,
    Pose::REST,
    &[(0., Pose::faded(0.).scaled(0.97)), (1., Pose::REST)],
);
/// `.ctx`'s padding, an entry's height and the least distance to the
/// window's edges.
const PAD: i32 = 5;
const ENTRY: u32 = 34;
const MARGIN: i32 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Item {
    Copy,
    Link,
    Save,
    Open,
}
impl Item {
    fn icon(self) -> &'static str {
        match self {
            Item::Copy => "copy",
            Item::Link => "link",
            Item::Save => "download",
            Item::Open => "popout",
        }
    }
    fn label(self) -> &'static str {
        match self {
            Item::Copy => web!("media.copyImage"),
            Item::Link => web!("media.copyImageLink"),
            Item::Save => web!("media.saveImage"),
            Item::Open => web!("media.openInNewTab"),
        }
    }
}
pub(super) struct Menu {
    at: (i32, i32),
    /// The lit entry, which the pointer and the keys share.
    cursor: usize,
    pressed: Option<usize>,
}
impl Gallery {
    /// What can be done with the picture on show: one that came from memory
    /// has no address to give away.
    pub(super) fn entries(&self) -> Vec<Item> {
        let mut entries = vec![Item::Copy];
        if self.address().is_some() {
            entries.push(Item::Link)
        }
        if self.saves() {
            entries.push(Item::Save)
        }
        if self.address().is_some() {
            entries.push(Item::Open)
        }
        entries
    }
}
impl Menu {
    /// The card and its entries: at the pointer, turned back from the edges
    /// of the window it would cross.
    fn layout(&self, page: Rect, g: &Gallery) -> (Rect, Vec<(Item, Rect)>) {
        let entries = g.entries();
        let widest = entries.iter().map(|e| width(e.label(), 14)).max();
        let w = (widest.unwrap_or(0) + 43 + 2 * PAD as u32).clamp(188, 260);
        let h = entries.len() as u32 * ENTRY + 2 * PAD as u32;
        let turned = |at: i32, size: u32, end: i32| {
            if at + size as i32 + MARGIN > end {
                (at - size as i32).max(MARGIN)
            } else {
                at
            }
        };
        let card = Rect::new(
            turned(self.at.0, w, page.x + page.width as i32),
            turned(self.at.1, h, page.y + page.height as i32),
            w,
            h,
        );
        let rows = (card.y + PAD..)
            .step_by(ENTRY as usize)
            .zip(entries)
            .map(|(y, e)| (e, Rect::new(card.x + PAD, y, w - 2 * PAD as u32, ENTRY)))
            .collect();
        (card, rows)
    }
    pub(super) fn entry_at(&self, page: Rect, g: &Gallery, x: i32, y: i32) -> Option<usize> {
        let (_, rows) = self.layout(page, g);
        rows.iter().position(|(_, r)| r.contains(x, y))
    }
}
impl ChatScene {
    /// The menu's events while it is open, and those that raise it.
    pub(super) fn gallery_menu_event(&mut self, event: &Event) -> bool {
        let page = self.gallery_page();
        let pointer = self.pointer;
        let Some(g) = self.images.gallery.as_mut() else {
            return false;
        };
        let stage = places(page, g.many()).stage;
        let raised = |at| {
            Some(Menu {
                at,
                cursor: 0,
                pressed: None,
            })
        };
        let on_stage = pointer.filter(|&(x, y)| stage.contains(x, y));
        let Some(menu) = &g.menu else {
            let at = match event {
                Event::Secondary => on_stage,
                Event::Key(Key::Menu) => Some((
                    stage.x + stage.width as i32 / 2,
                    stage.y + stage.height as i32 / 2,
                )),
                _ => return false,
            };
            g.held = None;
            g.pressed = None;
            g.menu = at.and_then(raised);
            return true;
        };
        let (card, rows) = menu.layout(page, g);
        let over = |at: Option<(i32, i32)>| {
            let (x, y) = at?;
            rows.iter().position(|(_, r)| r.contains(x, y))
        };
        let inside = pointer.is_some_and(|(x, y)| card.contains(x, y));
        let mut run = None;
        let Some(menu) = &mut g.menu else {
            return false;
        };
        match event {
            Event::Move(x, y) => {
                self.pointer = Some((*x, *y));
                if let Some(k) = over(self.pointer) {
                    menu.cursor = k
                }
            }
            Event::Down if inside => menu.pressed = over(pointer),
            Event::Up => run = menu.pressed.take().filter(|k| over(pointer) == Some(*k)),
            // The press goes on to what is under it, as on the web.
            Event::Down => {
                g.menu = None;
                return false;
            }
            Event::Secondary => g.menu = on_stage.filter(|_| !inside).and_then(raised),
            Event::Key(Key::Down) => menu.cursor = (menu.cursor + 1) % rows.len(),
            Event::Key(Key::Up) => menu.cursor = (menu.cursor + rows.len() - 1) % rows.len(),
            Event::Key(Key::Enter) => run = Some(menu.cursor),
            Event::Text(text) if text == " " => run = Some(menu.cursor),
            Event::Key(Key::Escape | Key::Menu) | Event::Scroll(_) | Event::Blur => g.menu = None,
            _ => {}
        }
        if let Some((item, _)) = run.and_then(|k| rows.get(k)) {
            g.menu = None;
            self.run_gallery_item(*item);
        }
        true
    }
    fn run_gallery_item(&mut self, item: Item) {
        let Some(g) = &self.images.gallery else {
            return;
        };
        let address = g.address().map(str::to_owned);
        match item {
            // A picture with no address of its own is copied as it is here.
            Item::Copy if g.source().is_empty() => {
                let frame = g.clip.as_ref().and_then(Clip::first).cloned();
                self.action = frame.map(Action::CopyPicture)
            }
            Item::Copy => {
                self.action = Some(Action::Photo(Photo {
                    source: g.source().into(),
                    want: Want::Copy,
                }))
            }
            Item::Link => self.action = address.map(Action::CopyAddress),
            Item::Save => self.save_viewed(),
            Item::Open => self.action = address.map(Action::OpenWeb),
        }
    }
    /// `.ctx`.
    pub(super) fn paint_gallery_menu(&self, s: &mut Surface, g: &Gallery) {
        let Some(menu) = &g.menu else {
            return;
        };
        let (card, rows) = menu.layout(self.gallery_page(), g);
        let id = (g.opening, menu.at);
        let pose = s.play("viewer menu", id, &RISE);
        s.group(pose, card, |s| {
            self.rail_pop_shadow(s, card, 10, 255);
            s.rounded(card, 10, PANEL);
            for (k, (item, r)) in rows.into_iter().enumerate() {
                let on = menu.cursor == k;
                let over = self.rail_tone(OVER);
                let clear = Color::rgba(over.r, over.g, over.b, 0);
                let ground = s.ease(
                    "viewer menu ground",
                    (id, k),
                    if on { over } else { clear },
                    FAST,
                );
                s.rounded(r, 6, ground);
                let ink = if on { INK } else { BODY };
                let ink = s.ease("viewer menu ink", (id, k), ink, FAST);
                let mark = if on { BODY } else { DIM };
                let y = r.y + (r.height as i32 - 15) / 2;
                stellarr_ui::icons::draw(s, item.icon(), r.x + 9, y, 15, mark);
                view::label(
                    s,
                    r.x + 34,
                    r.y + centred(14, r.height),
                    r.x + r.width as i32 - 9,
                    item.label(),
                    14,
                    ink,
                );
            }
        });
    }
    /// The open menu for readers.
    pub(super) fn accessible_gallery_menu(&self, tree: &mut Snapshot, g: &Gallery) -> bool {
        let Some(menu) = &g.menu else {
            return false;
        };
        let (card, rows) = menu.layout(self.gallery_page(), g);
        let mut node = Node::new(Role::Menu);
        node.set_label(web!("media.imageMenu"));
        tree.plain(Target::Read, card, node);
        for (k, (item, r)) in rows.into_iter().enumerate() {
            let mut node = Node::new(Role::MenuItem);
            node.set_label(item.label());
            tree.push(Target::Read, r, node, menu.cursor == k);
        }
        true
    }
}
