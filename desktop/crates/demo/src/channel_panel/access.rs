//! Keyboard entry and screen reader nodes for the channel panel: the
//! tabs, the close button, the search field and what is typed in it, one button per
//! result with the words of its card, and the current notice.
use super::list::{Kind, Target};
use super::materials::Item;
use super::*;
use crate::accessibility::groups::Groups;
use crate::accessibility::typed::Wrap;
use crate::accessibility::{Snapshot, Target as Node};
use crate::language::filled;
use crate::shell::into_view_beside;
use accesskit::{Live, Role};

impl ChatScene {
    /// The open panel or thread holds the keyboard, not the shell.
    pub(crate) fn panel_has_focus(&self) -> bool {
        self.panel.open && self.panel.focused
    }
    pub(crate) fn blur_panel(&mut self) {
        self.panel.focused = false;
        self.panel.keyboard = false;
    }
    /// Moves the keyboard to `t`, as a screen reader does. Every tab is a
    /// target; other controls must be on screen.
    pub(crate) fn focus_panel(&mut self, t: Target) -> bool {
        let valid =
            matches!(t, Target::Tab(n) if n < tabs().len()) || self.panel_targets().contains(&t);
        if !self.panel.open || self.panel.reading() || !valid {
            return false;
        }
        self.focus = Focus::default();
        let p = &mut self.panel;
        p.focused = true;
        p.keyboard = true;
        p.down = None;
        p.focus = Some(t);
        self.reveal_panel_target(t, into_view_beside);
        true
    }
    pub(crate) fn accessible_panel(&self, tree: &mut Snapshot) {
        let p = &self.panel;
        if !p.open || p.reading() {
            return;
        }
        let focus = if self.panel_has_focus() {
            p.focus
        } else {
            None
        };
        let frame = self.panel_rect();
        let body = self.panel_body();
        let rects = self.tab_rects().0;
        let mut groups = Groups::default();
        groups.turn(tree, Some((Role::TabList, web!("room.channelMaterials"))));
        for (n, (name, _)) in tabs().into_iter().enumerate() {
            let t = Target::Tab(n);
            groups.hold(tree, rects[n]);
            tree.control(Node::Panel(t), rects[n], Role::Tab, name, focus == Some(t))
                .set_selected(p.tab == n);
        }
        groups.turn(tree, None);
        let close = web!("room.closePanel");
        let t = Target::Close;
        tree.control(
            Node::Panel(t),
            self.close_rect(),
            Role::Button,
            close,
            focus == Some(t),
        );
        // The rest is the open tab's.
        groups.turn(tree, tabs().get(p.tab).map(|tab| (Role::TabPanel, tab.0)));
        for t in self.panel_targets() {
            let (role, name) = match t {
                Target::Tab(_) | Target::Close => continue,
                Target::Query => (Role::SearchInput, web!("common.search").to_owned()),
                Target::Row(i) => {
                    let Some(card) = p.rows.get(i) else { continue };
                    let words = format!("{}, {}: {}", card.author, card.stamp, card.preview);
                    (Role::Button, words)
                }
                Target::Unpin(i) => {
                    let Some(card) = p.rows.get(i) else { continue };
                    let name = &card.author;
                    let label = tr_fmt!(
                        "Odepnij wiadomość od {}",
                        "Unpin message from {}",
                        "Anheftung der Nachricht von {} lösen",
                        name
                    );
                    (Role::Button, label)
                }
                Target::Item(i) => {
                    let Some(item) = p.items.get(i) else { continue };
                    (Role::Button, item_label(item))
                }
                Target::Sound(i, part) => {
                    let Some(f) = p.items.get(i).and_then(Item::sound) else {
                        continue;
                    };
                    let (name, role) = self.clip_words(f, part);
                    (role, name)
                }
                Target::Retry => (Role::Button, web!("room.retry").to_owned()),
                Target::More => (Role::Button, web!("room.loadOlderIndex").to_owned()),
            };
            let clip = if t == Target::Query { frame } else { body };
            let Some(r) = self.panel_target_rect(t).and_then(|r| r.intersection(clip)) else {
                continue;
            };
            groups.hold(tree, r);
            let node = tree.control(Node::Panel(t), r, role, &name, focus == Some(t));
            match t {
                Target::Sound(i, part) => {
                    if let Some(f) = p.items.get(i).and_then(Item::sound) {
                        self.clip_node(node, f, part)
                    }
                }
                Target::Query => {
                    tree.typed(&p.query, Wrap::One);
                }
                _ => {}
            }
        }
        groups.turn(tree, None);
        // One live region: the web marks errors as alerts and the result
        // list as polite.
        let notice = p.layout.slots.iter().find_map(|slot| match slot.kind {
            Kind::Notice(text, _) => Some((text, Live::Polite)),
            Kind::Error(text, _) => Some((text, Live::Assertive)),
            _ => None,
        });
        if let Some((text, live)) = notice {
            tree.notice(body, text, live);
        }
    }
}

fn item_label(item: &Item) -> String {
    match item {
        Item::Tile {
            name,
            video: false,
            when,
            ..
        } => tr_fmt!(
            "Powiększ: {} ({})",
            "Zoom: {} ({})",
            "Vergrößern: {} ({})",
            name,
            when
        ),
        Item::Tile {
            name,
            plays: true,
            when,
            ..
        } => {
            let name = match name.as_str() {
                "" => web!("room.recording"),
                name => name,
            };
            let values = [("name", name), ("when", when.as_str())];
            filled(web_form!("room.playRecording"), &values)
        }
        Item::Tile { name, when, .. } => {
            format!("{}: {} ({})", web!("common.download"), name, when)
        }
        Item::File {
            name, size, when, ..
        } => format!("{}: {}, {size} ({})", web!("common.download"), name, when),
        Item::Sound { of, when } => format!("{} ({when})", of.file().name),
        Item::Link { title, when, .. } => format!("{title} ({when})"),
    }
}
