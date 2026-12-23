//! What the second button offers in a field, as the browser offers it on the
//! web: to cut, copy and paste, and to select all. One menu for every field
//! of the app, of the stage's window and of the sign-in form. Where a field
//! is, which one has the keyboard and what is selected there it has from the
//! reader's tree, which gets no words from a password or a code one types;
//! and the words themselves never come here.
use super::*;
use crate::accessibility::{
    Snapshot, Target,
    typed::{Field, Picked},
};
use crate::appearance::Tones;
use crate::context_menu::{self, Entry, Part, Place};
use accesskit::{Action as Request, Node, Role};

/// A longer selection than this is left as it is by a press, which costs a
/// step of the caret for every letter to select again.
const LONG: usize = 2000;

/// The entries, and what stands between the rows of the menu.
const ROWS: [Option<usize>; 5] = [Some(0), Some(1), Some(2), None, Some(3)];
const NAME: &str = "field menu";

fn labels() -> [&'static str; 4] {
    [
        tr!("Wytnij", "Cut", "Ausschneiden"),
        web!("common.copy"),
        tr!("Wklej", "Paste", "Einfügen"),
        tr!("Zaznacz wszystko", "Select all", "Alles auswählen"),
    ]
}
/// The keys that do the same.
fn keys() -> [&'static str; 4] {
    if cfg!(target_os = "macos") {
        ["⌘X", "⌘C", "⌘V", "⌘A"]
    } else {
        [
            tr!("Ctrl+X", "Ctrl+X", "Strg+X"),
            tr!("Ctrl+C", "Ctrl+C", "Strg+C"),
            tr!("Ctrl+V", "Ctrl+V", "Strg+V"),
            tr!("Ctrl+A", "Ctrl+A", "Strg+A"),
        ]
    }
}
/// Which of them the field allows now: nothing is cut or copied out of a
/// password or a code, and nothing changes what is only there to be read.
fn offered(field: &Field) -> [bool; 4] {
    let some = field.picked.as_ref().is_some_and(|p| p.anchor != p.caret);
    let full = field.picked.as_ref().is_none_or(|p| p.long > 0);
    [some && !field.fixed, some, !field.fixed, full]
}

/// What became of an input.
pub(crate) enum Took {
    /// It is not the menu's.
    Left,
    Kept,
    /// The field gets this key in its place.
    Gives(Key),
    /// The field is to have what the clipboard holds.
    Pastes,
}

/// Something with fields.
pub(crate) trait Fields {
    fn field_menu(&mut self) -> &mut FieldMenu;
    fn tree(&self) -> Snapshot;
    /// The pointer is over a field and nothing lies over it there.
    fn on_field(&self) -> bool;
    /// Under the caret, where that may be told.
    fn caret(&self) -> Option<(i32, i32)>;
    /// The menu key is for something that is in no field, whatever the tree
    /// says of the one under it.
    fn elsewhere(&self) -> bool {
        false
    }
    /// The window's size, and whether a finger points at it.
    fn window(&self) -> ((u32, u32), bool);
    fn give(&mut self, event: Event, now: u64);
}

#[derive(Default)]
pub(crate) struct FieldMenu {
    pointer: Option<(i32, i32)>,
    open: Option<Open>,
}
struct Open {
    at: (i32, i32),
    offered: [bool; 4],
    /// The lit entry, which the pointer and the keys share.
    cursor: Option<usize>,
    down: Option<usize>,
}

impl Open {
    fn new(at: (i32, i32), field: &Field) -> Self {
        Self {
            at,
            offered: offered(field),
            cursor: None,
            down: None,
        }
    }
    fn entry(&self, i: usize, coarse: bool) -> Entry<'static> {
        Entry {
            label: labels()[i],
            detail: (!coarse).then(|| keys()[i]),
            off: !self.offered[i],
            ..Entry::default()
        }
    }
    fn place(&self, (window, coarse): ((u32, u32), bool)) -> Place {
        let widths = (0..4).map(|i| self.entry(i, coarse).width());
        let parts = ROWS.map(|row| row.map_or(Part::Rule, |_| Part::Item));
        let place = Place::new(window, coarse, self.at, widths.max().unwrap_or(0), parts);
        let lit = ROWS
            .iter()
            .position(|r| r.is_some() && *r == self.cursor)
            .map_or(0, |k| place.showing(k));
        place.scrolled(lit)
    }
    fn step(&mut self, by: usize) {
        let from = self.cursor.unwrap_or(if by == 1 { 3 } else { 0 });
        let mut around = (1..=4).map(|n| (from + n * by) % 4);
        self.cursor = around.find(|&i| self.offered[i]);
    }
}

impl FieldMenu {
    pub(crate) fn close(&mut self) {
        self.open = None
    }
    pub(crate) fn is_open(&self) -> bool {
        self.open.is_some()
    }
    /// Over the open menu, which has the pointer whatever lies under it.
    pub(crate) fn cursor(&self, window: ((u32, u32), bool)) -> Option<Cursor> {
        let open = self.open.as_ref()?;
        let (x, y) = self.pointer?;
        let place = open.place(window);
        let row = place.row_at(x, y).and_then(|k| ROWS[k]);
        Some(match row {
            Some(i) if open.offered[i] => Cursor::Pointer,
            _ => Cursor::Default,
        })
    }
    /// A reader's pointer on an entry.
    pub(crate) fn point(&mut self, i: usize) -> bool {
        let open = self.open.as_mut().filter(|o| o.offered[i]);
        open.map(|o| o.cursor = Some(i)).is_some()
    }
    pub(crate) fn paint(&self, s: &mut Surface, tones: &Tones, window: ((u32, u32), bool)) {
        let Some(open) = &self.open else { return };
        let place = open.place(window);
        context_menu::paint_card(s, tones, NAME, open.at, place.card, |s| {
            for (&r, row) in place.rows.iter().zip(ROWS) {
                let Some(i) = row else {
                    context_menu::paint_rule(s, tones, r);
                    continue;
                };
                let (id, on) = ((NAME, open.at, i), open.cursor == Some(i));
                context_menu::paint_entry(s, tones, id, r, &open.entry(i, window.1), on);
            }
        });
    }
    /// The open menu for a reader, which has the keyboard until it closes.
    pub(crate) fn describe(&self, tree: &mut Snapshot, window: ((u32, u32), bool)) {
        let Some(open) = &self.open else { return };
        tree.items.iter_mut().for_each(|i| i.focused = false);
        let place = open.place(window);
        let mut node = Node::new(Role::Menu);
        node.set_label(tr!("Edycja", "Edit", "Bearbeiten"));
        let alone = open.cursor.is_none();
        tree.leave(None);
        tree.push(Target::FieldMenu(None), place.card, node, alone);
        tree.enter();
        for (&r, row) in place.rows.iter().zip(ROWS) {
            let Some(i) = row else { continue };
            let mut node = Node::new(Role::MenuItem);
            node.set_label(labels()[i]);
            if open.offered[i] {
                node.add_action(Request::Focus);
                node.add_action(Request::Click);
            } else {
                node.set_disabled();
            }
            let on = open.cursor == Some(i);
            tree.push(Target::FieldMenu(Some(i)), r, node, on);
        }
    }
}

/// Gives the menu an input before anything else has it.
pub(crate) fn event<F: Fields>(on: &mut F, e: &Event, now: u64) -> Took {
    let window = on.window();
    let menu = on.field_menu();
    match e {
        Event::Move(x, y) => menu.pointer = Some((*x, *y)),
        Event::Leave => menu.pointer = None,
        _ => {}
    }
    let pointer = menu.pointer;
    let Some(open) = &mut menu.open else {
        return raise(on, e, now);
    };
    let place = open.place(window);
    let inside = pointer.is_some_and(|(x, y)| place.card.contains(x, y));
    let row = pointer
        .and_then(|(x, y)| place.row_at(x, y))
        .and_then(|k| ROWS[k])
        .filter(|&i| open.offered[i]);
    match e {
        Event::Move(..) => {
            if inside {
                open.cursor = row;
            }
            Took::Kept
        }
        Event::Down if inside => {
            open.down = row;
            Took::Kept
        }
        // A press beside it closes it and still lands, where the pointer has
        // come to since.
        Event::Down | Event::Secondary if !inside => {
            menu.open = None;
            if let Some((x, y)) = pointer {
                on.give(Event::Move(x, y), now);
            }
            raise(on, e, now)
        }
        Event::Up => match (open.down.take(), row) {
            (Some(i), Some(up)) if i == up => choose(on, i),
            _ => Took::Kept,
        },
        Event::Key(Key::Down) => {
            open.step(1);
            Took::Kept
        }
        Event::Key(Key::Up) => {
            open.step(3);
            Took::Kept
        }
        Event::Key(Key::Home | Key::End) => {
            open.cursor = None;
            open.step(if matches!(e, Event::Key(Key::Home)) {
                1
            } else {
                3
            });
            Took::Kept
        }
        Event::Key(Key::Enter | Key::Submit) => match open.cursor {
            Some(i) => choose(on, i),
            None => Took::Kept,
        },
        Event::Key(Key::Escape | Key::Menu) => {
            menu.open = None;
            Took::Kept
        }
        Event::Blur | Event::Drop(_) => {
            menu.open = None;
            Took::Left
        }
        // The call's own keys work whatever is open.
        Event::Key(
            Key::Talk(_)
            | Key::VoiceLeave
            | Key::VoiceStopVideo
            | Key::VoicePanel
            | Key::VoiceCommand(_),
        )
        | Event::Leave
        | Event::Raw(_) => Took::Left,
        _ => Took::Kept,
    }
}

/// Opens the menu in the field a press or the menu key is for.
fn raise<F: Fields>(on: &mut F, e: &Event, now: u64) -> Took {
    let at = match e {
        Event::Secondary => {
            let Some((x, y)) = on.field_menu().pointer.filter(|_| on.on_field()) else {
                return Took::Left;
            };
            let Some(field) = on.tree().field_at(x, y) else {
                return Took::Left;
            };
            press(on, &field, now);
            (x, y)
        }
        Event::Key(Key::Menu) if !on.elsewhere() => {
            let Some(field) = on.tree().field_in_use() else {
                return Took::Left;
            };
            on.caret().unwrap_or(field.foot)
        }
        _ => return Took::Left,
    };
    let Some(field) = on.tree().field_in_use() else {
        return Took::Kept;
    };
    let mut open = Open::new(at, &field);
    if matches!(e, Event::Key(_)) {
        open.step(1);
    }
    on.field_menu().open = Some(open);
    Took::Kept
}

/// A finger has held still where the pointer is. True over a field with words
/// that may be told: the next two presses take the one there, and the second
/// goes on by words while it is held. Elsewhere, over a password and in an
/// empty field, there is only the menu to open.
pub(crate) fn word_under<F: Fields>(on: &mut F, now: u64) -> bool {
    let window = on.window();
    let menu = on.field_menu();
    let Some((x, y)) = menu.pointer else {
        return false;
    };
    if let Some(open) = &menu.open {
        if open.place(window).card.contains(x, y) {
            return false;
        }
        menu.open = None;
    }
    // What lies there may just have come from under the menu, and no press
    // before these two counts with them.
    on.give(Event::Move(x, y), now);
    let field = on.on_field().then(|| on.tree().field_at(x, y)).flatten();
    field.is_some_and(|f| f.picked.is_some_and(|p| p.long > 0))
}
/// Opens the menu for what a finger took, under the caret of the field in
/// use: the finger may have let go beside it.
pub(crate) fn offer<F: Fields>(on: &mut F) {
    if let Some(field) = on.tree().field_in_use() {
        let at = on.caret().unwrap_or(field.foot);
        on.field_menu().open = Some(Open::new(at, &field));
    }
}

/// The press puts the keyboard in the field and the caret where the pointer
/// is, but what is selected there stays selected.
fn press<F: Fields>(on: &mut F, field: &Field, now: u64) {
    let kept = match &field.picked {
        _ if !field.focused => None,
        // What is selected in a password cannot be told, so it is not lost.
        None => return,
        Some(p) if p.anchor.abs_diff(p.caret) > LONG && !p.whole() => return,
        Some(p) => (p.anchor != p.caret).then_some(p),
    };
    on.give(Event::Down, now);
    on.give(Event::Up, now);
    let (
        Some(kept),
        Some(Field {
            picked: Some(p), ..
        }),
    ) = (kept, on.tree().field_in_use())
    else {
        return;
    };
    let (from, to) = (kept.anchor.min(kept.caret), kept.anchor.max(kept.caret));
    if p.long != kept.long || !(from..=to).contains(&p.caret) {
        return;
    }
    if kept.whole() {
        return on.give(Event::Key(Key::SelectAll), now);
    }
    let way = |from: usize, to: usize| {
        let key = if to < from { Key::Left } else { Key::Right };
        std::iter::repeat_n(key, from.abs_diff(to))
    };
    for key in way(p.caret, kept.anchor) {
        on.give(Event::Key(key), now);
    }
    for key in way(kept.anchor, kept.caret) {
        on.give(Event::Extend(key), now);
    }
}

fn choose<F: Fields>(on: &mut F, i: usize) -> Took {
    on.field_menu().open = None;
    // An update may have taken the field away, or its words, since.
    let field = on.tree().field_in_use();
    match i {
        _ if !field.is_some_and(|f| offered(&f)[i]) => Took::Kept,
        0 => Took::Gives(Key::Cut),
        1 => Took::Gives(Key::Copy),
        2 => Took::Pastes,
        _ => Took::Gives(Key::SelectAll),
    }
}

impl Picked {
    fn whole(&self) -> bool {
        self.anchor.min(self.caret) == 0 && self.anchor.max(self.caret) == self.long
    }
}

impl Fields for ChatScene {
    fn field_menu(&mut self) -> &mut FieldMenu {
        &mut self.field_menu
    }
    fn tree(&self) -> Snapshot {
        Snapshot::new(1., None, Some(self))
    }
    fn on_field(&self) -> bool {
        // The page of an activity has a menu of its own.
        let page = |(x, y)| !self.in_popout() && self.page_under(x, y);
        let cursor = if self.in_popout() {
            self.pop_cursor()
        } else {
            Some(self.cursor())
        };
        cursor == Some(Cursor::Text) && !self.field_menu.pointer.is_some_and(page)
    }
    fn caret(&self) -> Option<(i32, i32)> {
        self.ime_position()
    }
    fn elsewhere(&self) -> bool {
        // A message has a menu of its own while its buttons have the keys.
        let button =
            |c| crate::transcript::entry_of(c).is_some() && !matches!(c, Control::EditField(_));
        self.focus.focused.is_some_and(button) || self.thread_message_picked()
    }
    fn window(&self) -> ((u32, u32), bool) {
        ((self.geometry.w, self.geometry.h), self.shell.coarse)
    }
    fn give(&mut self, event: Event, now: u64) {
        // The second button's press is not one of the first's in a row.
        self.clicks.forget();
        if self.in_popout() {
            self.popout_input(event, now);
        } else {
            self.event(event, now);
        }
    }
}
impl ChatScene {
    /// Gives a field's menu an input. None leaves it to the rest; the menu
    /// itself is always drawn anew.
    pub(crate) fn field_menu_event(&mut self, e: &Event, now: u64) -> Option<bool> {
        match event(self, e, now) {
            Took::Left => return None,
            Took::Kept => {}
            Took::Gives(key) => self.give(Event::Key(key), now),
            Took::Pastes => self.pastes = true,
        }
        // The key was the pointer's doing, which shows no outlines.
        match e {
            Event::Up => self.note_input(&Event::Down),
            Event::Move(..) => {}
            e => self.note_input(e),
        }
        Some(true)
    }
    /// See [`word_under`].
    pub fn word_under(&mut self, now: u64) -> bool {
        word_under(self, now)
    }
    /// See [`offer`].
    pub fn offer_picked(&mut self) {
        offer(self)
    }
    pub(crate) fn describe_field_menu(&self, tree: &mut Snapshot) {
        self.field_menu.describe(tree, self.window())
    }
    pub(crate) fn field_menu_cursor(&self) -> Option<Cursor> {
        self.field_menu.cursor(self.window())
    }
    pub(crate) fn paint_field_menu(&self, s: &mut Surface) {
        let tones = &self.appearance.tones;
        self.field_menu.paint(s, tones, self.window())
    }
    /// Whether a field is to have what the clipboard holds, once.
    pub fn takes_paste(&mut self) -> bool {
        std::mem::take(&mut self.pastes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A channel with these words in its field, the ones between two places
    /// selected.
    fn field(words: &str, from: usize, to: usize) -> ChatScene {
        let names = vec!["ogólny".into()];
        let mut c = ChatScene::writing(1280, 620, "Serwer".into(), "Ja".into(), names);
        c.event(Event::Text(words.into()), 0);
        c.event(Event::Key(Key::Home), 0);
        for _ in 0..from {
            c.event(Event::Key(Key::Right), 0);
        }
        for _ in from..to {
            c.event(Event::Extend(Key::Right), 0);
        }
        c
    }
    /// The second button on the field, past this much of its words.
    fn press_after(c: &mut ChatScene, words: &str) {
        let r = c.geometry.text;
        let x = r.x + stellarr_ui::text::width(words, 15) as i32;
        c.event(Event::Move(x, r.y + 11), 0);
        c.event(Event::Secondary, 0);
    }
    fn picked(c: &ChatScene) -> (Option<usize>, usize) {
        let draft = &c.room().draft;
        (draft.anchor, draft.caret)
    }
    fn offered(menu: &FieldMenu) -> [bool; 4] {
        menu.open.as_ref().expect("open").offered
    }
    /// The middle of an entry.
    fn at(menu: &FieldMenu, window: ((u32, u32), bool), i: usize) -> (i32, i32) {
        let place = menu.open.as_ref().expect("open").place(window);
        let row = ROWS.iter().position(|r| *r == Some(i)).unwrap();
        let r = place.rows[row];
        (r.x + r.width as i32 / 2, r.y + r.height as i32 / 2)
    }
    fn choose(c: &mut ChatScene, i: usize) {
        let (x, y) = at(&c.field_menu, c.window(), i);
        for e in [Event::Move(x, y), Event::Down, Event::Up] {
            c.event(e, 0);
        }
        assert!(!c.field_menu.is_open());
    }

    #[test]
    fn what_is_selected_stays_so_under_the_press_and_is_copied_or_cut() {
        let mut c = field("raz dwa trzy", 4, 7);
        press_after(&mut c, "raz d");
        assert_eq!(picked(&c), (Some(4), 7));
        assert_eq!(offered(&c.field_menu), [true; 4]);
        choose(&mut c, 1);
        assert_eq!(c.take_action(), Some(Action::Copy("dwa".into())));
        assert_eq!(picked(&c), (Some(4), 7));
        press_after(&mut c, "raz dw");
        choose(&mut c, 0);
        assert_eq!(c.take_action(), Some(Action::Copy("dwa".into())));
        assert_eq!(c.room().draft.body, "raz  trzy");
        // All of it selected is kept in one step.
        press_after(&mut c, "raz");
        choose(&mut c, 3);
        press_after(&mut c, "raz");
        assert_eq!(picked(&c), (Some(0), 9));
    }

    #[test]
    fn beside_the_selection_the_press_puts_the_caret_there() {
        let mut c = field("raz dwa trzy", 0, 3);
        press_after(&mut c, "raz dwa");
        assert_eq!(picked(&c), (None, 7));
        // Nothing is selected, so there is nothing to cut or copy.
        assert_eq!(offered(&c.field_menu), [false, false, true, true]);
        assert!(!c.takes_paste());
        choose(&mut c, 2);
        assert!(c.takes_paste() && !c.takes_paste());
        // What the app reads then goes in at the caret.
        c.event(Event::Text("!".into()), 0);
        assert_eq!(c.room().draft.body, "raz dwa! trzy");
        // An entry that is off takes no press and leaves the menu open.
        press_after(&mut c, "raz");
        let (x, y) = at(&c.field_menu, c.window(), 0);
        for e in [Event::Move(x, y), Event::Down, Event::Up] {
            c.event(e, 0);
        }
        assert!(c.field_menu.is_open() && c.take_action().is_none());
    }

    #[test]
    fn the_menu_key_opens_it_and_keys_choose() {
        let mut c = field("raz dwa", 0, 3);
        let key = |c: &mut ChatScene, key| c.event(Event::Key(key), 0);
        key(&mut c, Key::Menu);
        let lit = |c: &ChatScene| c.field_menu.open.as_ref().and_then(|o| o.cursor);
        assert_eq!(lit(&c), Some(0));
        key(&mut c, Key::Up);
        assert_eq!(lit(&c), Some(3));
        key(&mut c, Key::Escape);
        assert!(!c.field_menu.is_open());
        assert_eq!(picked(&c), (Some(0), 3));
        // With nothing selected the arrows pass what is off.
        key(&mut c, Key::End);
        key(&mut c, Key::Menu);
        assert_eq!(lit(&c), Some(2));
        key(&mut c, Key::Down);
        assert_eq!(lit(&c), Some(3));
        key(&mut c, Key::Enter);
        assert_eq!(picked(&c), (Some(0), 7));
        // Typing does not reach the field behind the menu.
        key(&mut c, Key::Menu);
        c.event(Event::Text("x".into()), 0);
        assert_eq!(c.room().draft.body, "raz dwa");
    }

    #[test]
    fn a_press_beside_it_closes_it_and_lands_and_elsewhere_it_stays_shut() {
        let mut c = field("raz", 0, 0);
        press_after(&mut c, "raz");
        let (_, r) = *(c.controls().iter())
            .find(|(c, _)| *c == Control::Emoji)
            .unwrap();
        for e in [Event::Move(r.x + 4, r.y + 4), Event::Down, Event::Up] {
            c.event(e, 0);
        }
        assert!(!c.field_menu.is_open() && c.emoji.is_open());
        c.event(Event::Key(Key::Escape), 0);
        // The room has no fields but its own.
        let v = c.geometry.viewport;
        c.event(Event::Move(v.x + 40, v.y + 40), 0);
        c.event(Event::Secondary, 0);
        assert!(!c.field_menu.is_open());
    }

    #[test]
    fn a_reader_has_the_menu_alone_in_focus() {
        let mut c = field("raz", 0, 0);
        c.event(Event::Key(Key::Menu), 0);
        let tree = c.tree();
        let focused: Vec<_> = tree.items.iter().filter(|i| i.focused).collect();
        assert_eq!(focused.len(), 1);
        assert_eq!(focused[0].node.role(), Role::MenuItem);
        assert_eq!(focused[0].node.label(), Some(labels()[2]));
        let items = tree
            .items
            .iter()
            .filter(|i| i.node.role() == Role::MenuItem);
        let off: Vec<_> = items.map(|i| i.node.is_disabled()).collect();
        assert_eq!(off, [true, true, false, false]);
        // What a reader presses is chosen, and only what is on.
        let press = |i: usize| tree.items.iter().rev().nth(3 - i).unwrap();
        assert!(!press(0).focus(None, Some(&mut c)));
        assert!(press(3).focus(None, Some(&mut c)));
        c.event(Event::Key(Key::Enter), 0);
        assert_eq!(picked(&c), (Some(0), 3));
    }

    #[test]
    fn a_password_is_pasted_and_never_copied() {
        let mut l = Login::new(900, 700, "https://stellarr.example".into());
        let secret = "hasło-CANARY";
        let field = |l: &Login, role| {
            let tree = l.tree();
            let i = tree.items.iter().find(|i| i.node.role() == role).unwrap();
            let r = i.node.bounds().unwrap();
            ((r.x0 + 30.) as i32, (r.y0 + 20.) as i32)
        };
        let press = |l: &mut Login, (x, y), e: Event| {
            assert!(l.event(Event::Move(x, y)).is_none());
            l.event(e)
        };
        let password = field(&l, Role::PasswordInput);
        for e in [Event::Down, Event::Up, Event::Text(secret.into())] {
            press(&mut l, password, e);
        }
        l.event(Event::Key(Key::SelectAll));
        press(&mut l, password, Event::Secondary);
        assert_eq!(offered(&l.field_menu), [false, false, true, true]);
        let paste = at(&l.field_menu, l.window(), 2);
        press(&mut l, paste, Event::Down);
        assert!(press(&mut l, paste, Event::Up).is_none());
        assert!(l.takes_paste());
        // It was selected and still is, so the paste takes its place; and the
        // keys copy no more than the menu.
        for key in [Key::Copy, Key::Cut] {
            assert!(l.event(Event::Key(key)).is_none());
        }
        l.event(Event::Text("nowe".into()));
        l.event(Event::Key(Key::SelectAll));
        l.event(Event::Key(Key::Backspace));
        // A name is copied from its field.
        let name = field(&l, Role::TextInput);
        for e in [Event::Down, Event::Up, Event::Text("ada".into())] {
            press(&mut l, name, e);
        }
        l.event(Event::Key(Key::SelectAll));
        press(&mut l, name, Event::Secondary);
        let copy = at(&l.field_menu, l.window(), 1);
        press(&mut l, copy, Event::Down);
        let Some(LoginAction::Clip(text)) = press(&mut l, copy, Event::Up) else {
            panic!("nothing copied")
        };
        assert_eq!(text.reveal(), "ada");
        // A finger takes the word there, and of a password only has the menu.
        l.event(Event::Move(password.0, password.1));
        assert!(!l.word_under());
        l.event(Event::Move(name.0, name.1));
        assert!(l.word_under());
        for e in [Event::Down, Event::Up, Event::Down, Event::Up] {
            l.event(e);
        }
        l.offer_picked();
        assert_eq!(offered(&l.field_menu), [true; 4]);
    }

    #[test]
    fn a_finger_beside_the_open_menu_takes_a_word_and_on_it_none() {
        let mut c = field("raz dwa trzy", 0, 3);
        let r = c.geometry.text;
        let over = |c: &mut ChatScene, (x, y)| {
            c.event(Event::Move(x, y), 0);
            c.word_under(0)
        };
        press_after(&mut c, "raz dwa trzy");
        let entry = at(&c.field_menu, c.window(), 3);
        assert!(!over(&mut c, entry) && c.field_menu.is_open());
        // The menu opens up or down from the press, and to its right.
        assert!(over(&mut c, (r.x + 4, r.y + 11)) && !c.field_menu.is_open());
        for e in [Event::Down, Event::Up, Event::Down, Event::Up] {
            c.event(e, 0);
        }
        assert_eq!(picked(&c), (Some(0), 3));
        c.offer_picked();
        assert_eq!(offered(&c.field_menu), [true; 4]);
        // Not in the room, whose words have a menu of their own.
        c.event(Event::Key(Key::Escape), 0);
        let v = c.geometry.viewport;
        assert!(!over(&mut c, (v.x + 40, v.y + 40)));
    }
}
