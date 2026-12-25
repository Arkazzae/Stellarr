//! The pointer over what lies over the page: menus, panels and windows
//! light what it is on in the very next frame, and nothing behind them.
use super::*;
use crate::accessibility::Snapshot;
use std::sync::Arc;
use stellarr_client::{Message as Wire, chat_ops::admin};
use stellarr_ui::motion::Reduce;
use stellarr_ui::paint::{Command, Rect};

fn wire(id: &str, author: &str, content: &str) -> Wire {
    let mut m = Wire {
        id: id.into(),
        channel_id: "one".into(),
        content: content.into(),
        created_at: "2026-12-19T17:40:00Z".into(),
        ..Default::default()
    };
    m.author.id = author.into();
    m.author.display_name = author.into();
    m
}
fn members() -> Vec<stellarr_client::Member> {
    let member = |id: &str, name: &str, presence: &str| stellarr_client::Member {
        id: id.into(),
        display_name: name.into(),
        presence: presence.into(),
        ..Default::default()
    };
    let mut all = vec![
        member("ja", "Ja", "online"),
        member("mira", "Mira", "idle"),
        member("emil", "Emil", "offline"),
    ];
    all.extend((0..40).map(|i| member(&format!("m{i}"), &format!("Osoba {i}"), "online")));
    all
}
/// A server its member may arrange, with enough of everything to scroll.
fn page(w: u32, h: u32) -> ChatScene {
    let names = vec!["one".into(), "two".into()];
    let mut c = ChatScene::writing(w, h, "Klub".into(), "Ja".into(), names);
    c.channels(vec![Default::default(); 2]);
    c.voice = Some(stellarr_client::voice::fixture());
    c.me_id("ja".into());
    let rooms = [
        ("one", "text", "a"),
        ("Przy ognisku", "voice", "a"),
        ("two", "text", "b"),
        ("Planowanie", "voice", "b"),
    ]
    .map(|(name, kind, section)| admin::Room {
        id: name.into(),
        kind: kind.into(),
        name: name.into(),
        section_id: Some(section.into()),
        topic: String::new(),
        user_limit: 1,
    });
    let sections = ["a", "b"].map(|id| admin::access::Section {
        id: id.into(),
        name: id.into(),
    });
    let layout = admin::order::Layout {
        rooms: rooms.to_vec(),
        sections: sections.to_vec(),
    };
    c.navigation(Arc::new(layout), &["one".into(), "two".into()]);
    let may = ["manageChannels", "manageServer", "manageRoles"];
    let may = may.into_iter().chain(["manageMessages", "createInvites"]);
    c.composer_permissions(may.map(String::from).collect());
    c.roster_members(&members());
    c.show_roster(w >= 1024);
    c.relayout();
    let old = (0..30).map(|i| (["mira", "emil"][i % 2], "Dawniej"));
    let new = [
        ("mira", "Kto idzie na spacer? https://example.com/trasa"),
        ("emil", "Ja, i zabieram `mapę`"),
        ("mira", "Do zobaczenia przy bramie"),
    ];
    let rows: Vec<_> = old
        .chain(new)
        .enumerate()
        .map(|(i, (who, words))| Arc::new(wire(&i.to_string(), who, words)))
        .collect();
    let rows = rows.iter().map(|m| Message {
        raw: Some(m),
        id: &m.id,
        name: &m.author.display_name,
        author_id: &m.author.id,
        created_at: &m.created_at,
        own: false,
        edited: false,
        likes: 0,
        liked: false,
        reply: None,
        content: &m.content,
    });
    c.snapshot(0, rows, false);
    c
}

/// What the scene draws once everything on it rests.
struct Eye(Surface);
impl Eye {
    fn new(c: &ChatScene) -> Self {
        Self(Surface::recorder(c.geometry.w, c.geometry.h))
    }
    fn see(&mut self, c: &ChatScene) -> Vec<Command> {
        self.0.reset();
        c.draw(&mut self.0);
        self.0.commands().to_vec()
    }
}

/// What a screen reader finds on screen, by role and name, and where.
fn found(c: &ChatScene) -> Vec<(String, Rect)> {
    let named = |i: &crate::accessibility::Item| {
        let (b, name) = (i.node.bounds()?, i.node.label().or(i.node.value())?);
        let r = Rect::new(
            b.x0 as i32,
            b.y0 as i32,
            (b.x1 - b.x0) as u32,
            (b.y1 - b.y0) as u32,
        );
        Some((format!("{:?} {name}", i.node.role()), r))
    };
    let tree = Snapshot::new(1., None, Some(c));
    tree.items.iter().filter_map(named).collect()
}
fn middle(r: Rect) -> (i32, i32) {
    (r.x + r.width as i32 / 2, r.y + r.height as i32 / 2)
}
/// The last of that name, which lies on top.
fn place(c: &ChatScene, name: &str) -> Rect {
    let all = found(c);
    let at = all.iter().rfind(|(n, _)| n == name);
    at.unwrap_or_else(|| panic!("no {name} in {all:#?}")).1
}

/// What opens a dialog or a menu over the page, and whether the right button
/// does.
const OVER: [(&str, bool); 11] = [
    ("Button Ja", false),
    ("Button Emoji", false),
    ("Button Utwórz kanał", false),
    ("Button Zaproś na serwer", false),
    ("Button Edytuj serwer", false),
    ("Button Ustawienia sekcji a", false),
    ("Button Ustawienia użytkownika", false),
    ("Button Otwórz powiadomienia", false),
    ("Button Profil: mira", false),
    ("Button one", true),
    ("Button Mira", true),
];
/// And what opens in the page or beside it.
const BESIDE: [(&str, bool); 3] = [
    ("Button Dodaj serwer i więcej", false),
    ("Button Panel kanału", false),
    ("Button Przy ognisku", false),
];
fn open(c: &mut ChatScene, name: &str, second: bool) {
    let (x, y) = middle(place(c, name));
    c.event(Event::Move(x, y), 0);
    if second {
        c.event(Event::Secondary, 0);
    } else {
        c.event(Event::Down, 0);
        c.event(Event::Up, 0);
    }
    c.take_action();
}
/// Where to go with the pointer: over everything once, but over a few of a
/// list's choices only.
fn round(c: &ChatScene) -> Vec<(String, (i32, i32))> {
    let mut choices = 0;
    let mut all = found(c);
    all.retain(|(name, _)| {
        choices += usize::from(name.starts_with("ListBoxOption"));
        choices < 12 || !name.starts_with("ListBoxOption")
    });
    let spots = all.into_iter().map(|(name, r)| (name, middle(r)));
    let (w, h) = (c.geometry.w as i32, c.geometry.h as i32);
    spots
        .filter(|(_, (x, y))| (0..w).contains(x) && (0..h).contains(y))
        .collect()
}

#[test]
fn what_a_move_lights_or_leaves_shows_in_the_next_frame() {
    for (name, second) in OVER.into_iter().chain(BESIDE) {
        let mut c = page(1280, 800);
        open(&mut c, name, second);
        let mut eye = Eye::new(&c);
        let mut shown = eye.see(&c);
        let mut go = |c: &mut ChatScene, e: Event, at: &str| {
            let asked = c.event(e, 0);
            let now = eye.see(c);
            assert!(asked || now == shown, "{name}: {at}");
            shown = now;
        };
        let round = round(&c);
        for (at, (x, y)) in &round {
            go(&mut c, Event::Move(*x, *y), at);
        }
        for (at, (x, y)) in &round {
            go(&mut c, Event::Leave, &format!("out from {at}"));
            go(&mut c, Event::Move(*x, *y), &format!("back to {at}"));
        }
    }
}

/// The box of what `name` opened.
fn over(c: &ChatScene, name: &str) -> Rect {
    let tree = Snapshot::new(1., None, Some(c));
    let over = tree.items.iter().rfind(|i| {
        let role = format!("{:?}", i.node.role());
        role.contains("Dialog") || role == "Menu"
    });
    let b = over.and_then(|i| i.node.bounds()).expect(name);
    let (w, h) = ((b.x1 - b.x0) as u32, (b.y1 - b.y0) as u32);
    Rect::new(b.x0 as i32, b.y0 as i32, w, h)
}
/// What of the page is lit for the pointer.
fn lit(c: &ChatScene) -> String {
    let own = |c: &Control| matches!(c, Control::RailMenu(_) | Control::EntryMenu(_));
    let hovered = c.focus.hovered.filter(|c| !own(c));
    let bars = (c.pointed_view(), c.over_people());
    format!("{hovered:?} {:?} {bars:?}", c.washed_entries())
}

#[test]
fn nothing_behind_a_dialog_or_a_menu_is_lit() {
    let dark = format!(
        "{:?} {:?} {:?}",
        None::<()>,
        [None::<()>; 2],
        (None::<()>, false)
    );
    for (name, second) in OVER {
        let mut c = page(1280, 800);
        open(&mut c, name, second);
        let (mut eye, r) = (Eye::new(&c), over(&c, name));
        for i in 0..25 {
            let (x, y) = (r.width as i32 * (i % 5), r.height as i32 * (i / 5));
            c.event(Event::Move(r.x + 4 + x / 5, r.y + 4 + y / 5), 0);
            assert_eq!(lit(&c), dark, "{name}: {i}");
            // Somebody starts typing, a member comes, a channel changes.
            let shown = eye.see(&c);
            c.refresh();
            assert!(eye.see(&c) == shown, "{name}: {i}");
            c.relayout();
            assert!(eye.see(&c) == shown, "{name}: {i}");
        }
    }
}

/// Frames as a window shows them, 16 ms apart, and what of two in a row and
/// of three differs outside a dialog.
struct Film {
    s: Surface,
    last: [Vec<u8>; 2],
    now: u64,
}
impl Film {
    fn next(&mut self, c: &mut ChatScene, apart: impl Fn(i32, i32) -> bool) -> (usize, usize) {
        self.now += 16;
        c.advance(self.now);
        self.s.frame(self.now, Reduce::Off);
        c.draw(&mut self.s);
        let new = self.s.pixels();
        let [before, last] = &self.last;
        let (mut moved, mut strayed) = (0, 0);
        for i in (0..before.len().min(new.len())).step_by(4) {
            let at = (i / 4) as u32;
            let (x, y) = (at % self.s.width(), at / self.s.width());
            if last[i..i + 3] == new[i..i + 3] || !apart(x as i32, y as i32) {
                continue;
            }
            moved += 1;
            // Neither brighter nor darker than the frames on either side.
            strayed += usize::from((i..i + 3).any(|k| {
                let (from, to) = (before[k].min(new[k]), before[k].max(new[k]));
                last[k] + 3 < from || last[k] > to.saturating_add(3)
            }));
        }
        self.last.swap(0, 1);
        self.last[1] = new.to_vec();
        (moved, strayed)
    }
}
#[test]
fn the_page_behind_a_dialog_only_darkens_as_it_opens() {
    let name = "Button Utwórz kanał";
    let mut c = page(900, 640);
    let mut film = Film {
        s: Surface::new(900, 640),
        last: Default::default(),
        now: 0,
    };
    // Dots that go up and down for as long as Mira types.
    c.on_typing(0, "mira".into(), "Mira".into(), u64::MAX);
    let typed = c.geometry.viewport.y + c.geometry.viewport.height as i32 - 30;
    // The messages make room for their line first.
    for wait in [0, 1000, 0] {
        film.now += wait;
        film.next(&mut c, |_, _| false);
    }
    open(&mut c, name, false);
    let r = over(&c, name);
    let (x, y) = middle(r);
    let apart = |x: i32, y: i32| {
        let beside = x < r.x - 40 || x >= r.x + r.width as i32 + 40;
        y < typed && (beside || y < r.y - 40 || y >= r.y + r.height as i32 + 40)
    };
    for i in 0..28 {
        let (across, down) = (i * 7 % 160 - 80, i * 5 % 120 - 60);
        c.event(Event::Move(x + across, y + down), film.now);
        if i % 7 == 3 {
            c.relayout()
        }
        let (moved, strayed) = film.next(&mut c, apart);
        assert_eq!(strayed, 0, "frame {i}");
        assert!(i < 24 || moved == 0, "frame {i}, {moved} points");
    }
}
