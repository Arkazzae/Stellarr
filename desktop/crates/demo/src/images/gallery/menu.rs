//! The picture's menu, after the web's `MediaMenu`: copy it, copy its
//! address, save it, open it in the browser. A right press anywhere on the
//! stage raises it, or the menu key.
use super::*;
use crate::accessibility::{Snapshot, Target};
use crate::context_menu::{Entry, Part, Place};
use accesskit::{Node, Role};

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
    fn label(self, video: bool) -> &'static str {
        match self {
            Item::Copy => web!("media.copyImage"),
            Item::Link if video => web!("media.copyLink"),
            Item::Link => web!("media.copyImageLink"),
            Item::Save if video => web!("media.saveFile"),
            Item::Save => web!("media.saveImage"),
            Item::Open => web!("media.openInNewTab"),
        }
    }
    fn entry(self, video: bool) -> Entry<'static> {
        Entry {
            icon: Some(self.icon()),
            label: self.label(video),
            ..Entry::default()
        }
    }
}
pub(super) struct Menu {
    at: (i32, i32),
    /// The lit entry, which the pointer and the keys share.
    pub(super) cursor: usize,
    pressed: Option<usize>,
}
impl Gallery {
    /// What can be done with the picture on show: one that came from memory
    /// has no address to give away, and a video is not copied.
    pub(super) fn entries(&self) -> Vec<Item> {
        let mut entries = vec![];
        if self.video.is_none() {
            entries.push(Item::Copy)
        }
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
impl ChatScene {
    /// Where the open menu of `g` and its entries lie, the lit one in view.
    fn gallery_menu_place(&self, menu: &Menu, g: &Gallery) -> (Place, Vec<Item>) {
        let entries = g.entries();
        let wide = entries
            .iter()
            .map(|e| e.entry(g.video.is_some()).width())
            .max();
        let window = (self.geometry.w, self.geometry.h);
        let parts = entries.iter().map(|_| Part::Item);
        let coarse = self.shell.coarse;
        let place = Place::new(window, coarse, menu.at, wide.unwrap_or(0), parts);
        let scroll = place.showing(menu.cursor);
        (place.scrolled(scroll), entries)
    }
    /// Whether an entry of the open menu is at `(x, y)`; none without one.
    pub(super) fn on_gallery_menu(&self, g: &Gallery, x: i32, y: i32) -> Option<bool> {
        let (place, _) = self.gallery_menu_place(g.menu.as_ref()?, g);
        Some(place.row_at(x, y).is_some())
    }
    /// The menu's events while it is open, and those that raise it.
    pub(super) fn gallery_menu_event(&mut self, event: &Event) -> bool {
        let page = self.gallery_page();
        let pointer = self.pointer;
        let Some(g) = &self.images.gallery else {
            return false;
        };
        let stage = places(page, g.many()).stage;
        let open = g.menu.as_ref().map(|m| self.gallery_menu_place(m, g));
        let Some(g) = &mut self.images.gallery else {
            return false;
        };
        let raised = |at| {
            Some(Menu {
                at,
                cursor: 0,
                pressed: None,
            })
        };
        let on_stage = pointer.filter(|&(x, y)| stage.contains(x, y));
        let (Some(menu), Some((place, entries))) = (&mut g.menu, open) else {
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
        let over = |at: Option<(i32, i32)>| at.and_then(|(x, y)| place.row_at(x, y));
        let inside = pointer.is_some_and(|(x, y)| place.card.contains(x, y));
        let count = entries.len();
        let mut run = None;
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
            Event::Key(Key::Down) => menu.cursor = (menu.cursor + 1) % count,
            Event::Key(Key::Up) => menu.cursor = (menu.cursor + count - 1) % count,
            Event::Key(Key::Enter) => run = Some(menu.cursor),
            Event::Text(text) if text == " " => run = Some(menu.cursor),
            Event::Key(Key::Escape | Key::Menu) | Event::Scroll(_) | Event::Blur => g.menu = None,
            _ => {}
        }
        if let Some(item) = run.and_then(|k| entries.get(k)) {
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
    pub(super) fn paint_gallery_menu(&self, s: &mut Surface, g: &Gallery) {
        let Some(menu) = &g.menu else {
            return;
        };
        let (place, entries) = self.gallery_menu_place(menu, g);
        let id = (g.opening, menu.at);
        self.paint_context_menu(s, "picture menu", id, place.card, |s| {
            for (k, (item, &r)) in entries.into_iter().zip(&place.rows).enumerate() {
                let id = ("picture menu", id, k);
                let entry = place.entry(k, item.entry(g.video.is_some()));
                self.paint_context_entry(s, id, r, &entry, menu.cursor == k);
            }
        });
    }
    /// The open menu for readers.
    pub(super) fn accessible_gallery_menu(&self, tree: &mut Snapshot, g: &Gallery) -> bool {
        let Some(menu) = &g.menu else {
            return false;
        };
        let (place, entries) = self.gallery_menu_place(menu, g);
        let mut node = Node::new(Role::Menu);
        let video = g.video.is_some();
        node.set_label(if video {
            web!("media.clipMenu")
        } else {
            web!("media.imageMenu")
        });
        tree.plain(Target::Read, place.card, node);
        tree.enter();
        for (k, (item, r)) in entries.into_iter().zip(place.rows).enumerate() {
            let lit = menu.cursor == k;
            let name = item.label(video);
            let node = tree.control(Target::Viewer(k), r, Role::MenuItem, name, lit);
            node.add_action(accesskit::Action::Click);
        }
        true
    }
}
