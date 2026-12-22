//! An event's window and the list of the coming ones for a screen reader:
//! modal dialogs, as on the web. Every event of the list is in the tree, also
//! one scrolled out of view: moving to it scrolls it in, as Tab does.
use super::*;
use crate::accessibility::{Snapshot, Target};
use accesskit::{Node, Role};

fn dialog(tree: &mut Snapshot, r: Rect, name: &str, about: &str) {
    let mut node = Node::new(Role::Dialog);
    node.set_label(name);
    if !about.is_empty() {
        node.set_description(about);
    }
    node.set_modal();
    tree.plain(Target::Read, r, node);
    tree.enter();
}

impl ChatScene {
    /// The window or the list, whichever is open. False while neither is.
    pub(in crate::chat_ops) fn accessible_events(&self, tree: &mut Snapshot) -> bool {
        self.accessible_event_window(tree) || self.accessible_events_list(tree)
    }
    fn accessible_event_window(&self, tree: &mut Snapshot) -> bool {
        let Some(window) = self.window() else {
            return false;
        };
        if let Some(l) = self.gone_layout() {
            dialog(
                tree,
                l.frame,
                web!("event.goneTitle"),
                web!("event.goneBody"),
            );
            let on = window.focus == Some(Spot::Close);
            let name = web!("common.close");
            tree.control(Target::Meeting(0), l.close, Role::Button, name, on);
        } else if let (Some(at), Some(card)) = (self.window_place(), &window.shown) {
            let name = card.event.name.as_str();
            dialog(tree, card.frame(&at), name, "");
            let page = Rect::new(0, 0, self.geometry.w, self.geometry.h);
            self.read_event(tree, card, &at, page, |k, part| {
                let on = window.focus == Some(Spot::Part(part));
                (Target::Meeting(k), on)
            });
        }
        true
    }
    fn accessible_events_list(&self, tree: &mut Snapshot) -> bool {
        let (Some(list), Some(l)) = (self.events_list(), self.events_list_layout()) else {
            return false;
        };
        dialog(tree, l.frame, web!("event.list"), "");
        if !list.loading && l.rows.is_empty() {
            let mut node = Node::new(Role::Label);
            node.set_value(web!("event.listEmpty"));
            tree.plain(Target::Read, l.view(), node);
        }
        for (k, item) in self.events_list_items().into_iter().enumerate() {
            let (r, name) = match item {
                Item::New => (l.new, web!("event.new").to_owned()),
                Item::Row(i) => {
                    let row = l.rows.iter().find(|row| row.at == i);
                    let words = row.map(|row| {
                        let about: Vec<_> = row.line.iter().map(|(_, line)| line.trim()).collect();
                        let words = [&list.rows[i].name, &about.join(" "), row.mark.unwrap_or("")];
                        let words: Vec<_> = words.into_iter().filter(|w| !w.is_empty()).collect();
                        words.join(", ")
                    });
                    (row.map(|row| row.rect), words.unwrap_or_default())
                }
            };
            if let Some(r) = r {
                let on = list.focus == Some(item);
                tree.control(Target::Meeting(k), r, Role::Button, &name, on);
            }
        }
        true
    }
    /// A reader moved to control `k` of the window or of the list.
    pub(crate) fn focus_meeting(&mut self, k: usize) -> bool {
        if let Some(&(spot, _)) = self.window_spots().get(k) {
            if let Some(window) = self.window_mut() {
                window.focus = Some(spot);
            }
            return true;
        }
        let item = self.events_list_items().get(k).copied();
        if let Some(item) = item {
            self.focus_events_item(item);
        }
        item.is_some()
    }
}

#[test]
fn a_reader_picks_an_event_from_the_list_and_works_its_window() {
    use crate::accessibility::Item as Read;
    use crate::chat_ops::event::tests::meeting;
    let rooms = vec!["general".into()];
    let mut c = ChatScene::connected(1280, 400, "S".into(), "Me".into(), rooms);
    c.open_events(None);
    c.take_action();
    let of = |i: usize| {
        let mut e = meeting(&format!("e{i}"), &format!("2098-11-2{i}T19:00:00Z"), None);
        e.name = format!("Spotkanie {i}");
        e
    };
    let rows = (1..9).map(of).collect();
    c.chat_result(0, ResultView::Agenda(View::Events(rows)));
    let read = |c: &ChatScene| Snapshot::new(1., None, Some(c)).items;
    let named = |c: &ChatScene, name: &str| -> Read {
        let with = |i: &Read| i.node.label().is_some_and(|l| l.starts_with(name));
        read(c).into_iter().find(with).expect(name)
    };
    assert_eq!(read(&c)[0].node.label(), Some(web!("event.list")));
    // The last one is out of view until a reader goes to it.
    assert!(named(&c, "Spotkanie 8").focus(None, Some(&mut c)));
    assert!(named(&c, "Spotkanie 8").focused && c.events_list().unwrap().scroll > 0);
    c.event(Event::Key(Key::Enter), 0);
    let tree = read(&c);
    assert_eq!(tree[0].node.role(), Role::Dialog);
    assert_eq!(tree[0].node.label(), Some("Spotkanie 8"));
    let sign = named(&c, web!("event.signUp"));
    assert!(sign.focus(None, Some(&mut c)));
    c.event(Event::Key(Key::Enter), 0);
    let Some(Action::Chat(_, Op::Tagged(_, op))) = c.take_action() else {
        panic!("the sign-up goes out")
    };
    assert!(matches!(*op, Op::Agenda(Request::Attend(id, _, true)) if id == "e8"));
}
