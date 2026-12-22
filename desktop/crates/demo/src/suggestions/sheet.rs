//! The phone's way into the commands, from the plus: a search, the things to
//! add as tiles, then the rest in their groups, the web's `CommandSheet`. It
//! is modal: Escape, the grip and a press beside it close it, and Tab stays
//! in it. Choosing closes it first, so what the entry opens has the window
//! to itself.
use super::arguments::{Typed, one_line};
use super::commands::{Base, icon_tile};
use super::people::{RISE, pen_amid, scroll_mark};
use super::registry::{Entry, Group, What};
use super::*;
use crate::accessibility::typed::Wrap;
use crate::login::check;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::{Calm, Pose};
use stellarr_ui::text::{LineBox, centred};

/// `.sheet`: at most this wide, 48 px short of the window, with 8 px at its
/// sides and 16 under it.
const WIDE: u32 = 520;
const SIDE: i32 = 8;
const FOOT: i32 = 16;
/// Its edge and 6 px, the grip, the search with the 6 px under it.
const GRIP: Rect = Rect {
    x: 0,
    y: 7,
    width: 64,
    height: 24,
};
const FIND: i32 = 31;
const HEAD: i32 = FIND + 44 + 6;
/// `.tiles`: 72 px at the least, 6 px apart.
const TILE: i32 = 72;
const GAP: i32 = 6;
const ROW: i32 = 52;
const CAPTION: i32 = 31;
const EMPTY: i32 = 20 + 21 + 20;
const TILE_FACE: Face = Face::new(13, 500);

/// What Tab stops at and a press reaches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stop {
    Grip,
    Find,
    Entry(usize),
}

pub(super) struct Sheet {
    /// The composer it was opened from, where what is chosen goes.
    desk: Desk,
    base: Base,
    find: Draft,
    focus: Option<Stop>,
    pressed: Option<Stop>,
    scroll: i32,
}

/// One entry: a command, or the formatting, whose button is not in the
/// phone's row.
struct Item {
    /// None for a tile.
    group: Option<Group>,
    entry: Option<Entry>,
}
impl Item {
    fn blocked(&self) -> bool {
        self.entry.as_ref().is_some_and(|e| e.blocked.is_some())
    }
    fn label(&self) -> &str {
        match &self.entry {
            Some(entry) => &entry.label,
            None => web!("composer.format"),
        }
    }
    fn detail(&self) -> String {
        match &self.entry {
            Some(entry) => entry.owner().unwrap_or_else(|| format!("/{}", entry.name)),
            None => web!("composer.commands.formatDetail").to_owned(),
        }
    }
    fn icon(&self) -> &'static str {
        self.entry.as_ref().map_or("textFormat", |e| e.icon)
    }
    /// Whether the search finds it by any of its names.
    fn found(&self, query: &str) -> bool {
        let holds = |name: &str| check::fold(name).contains(query);
        if query.is_empty() || holds(self.label()) {
            return true;
        }
        let Some(entry) = &self.entry else {
            return false;
        };
        holds(&entry.name)
            || holds(&entry.alias)
            || matches!(entry.what, What::Bot(_))
                && (holds(&entry.summary) || entry.owner().is_some_and(|owner| holds(&owner)))
    }
}

/// Where the sheet's parts are. What scrolls is placed in its own window,
/// from the top of all of it.
struct Laid {
    card: Rect,
    view: Rect,
    items: Vec<(Item, Rect)>,
    captions: Vec<(Group, i32)>,
    /// The width of a tile's words.
    room: u32,
    high: i32,
}
impl Laid {
    fn grip(&self) -> Rect {
        let x = self.card.x + (self.card.width - GRIP.width) as i32 / 2;
        Rect::new(x, self.card.y + GRIP.y, GRIP.width, GRIP.height)
    }
    fn find(&self) -> Rect {
        let wide = self.card.width.saturating_sub(2 * (SIDE as u32 + 6));
        Rect::new(self.card.x + SIDE + 6, self.card.y + FIND, wide, 44)
    }
    /// The words in the search, after its icon.
    fn words(&self) -> Rect {
        let r = self.find();
        Rect::new(r.x + 39, r.y + 1, r.width.saturating_sub(52), r.height - 2)
    }
    fn max(&self) -> i32 {
        (self.high - self.view.height as i32).max(0)
    }
}

impl Sheet {
    /// What the commands are looked for by.
    fn typed<'a>(&'a self, ime: &'a str) -> Typed<'a> {
        Typed {
            draft: &self.find,
            ime,
            face: Face::new(16, 400),
        }
    }
    /// Gives the keys to a stop, and brings an entry into sight.
    fn go_to(&mut self, laid: &Laid, stop: Stop) {
        self.focus = Some(stop);
        if let Stop::Entry(i) = stop {
            let r = laid.items[i].1;
            let low = r.y + r.height as i32 - laid.view.height as i32;
            self.scroll = self.scroll.min(laid.max()).min(r.y).max(low);
        }
    }
}

impl ChatScene {
    /// Opens over the draft `base`, which the entries leave behind.
    pub(super) fn open_sheet(&mut self, base: Base) {
        let Some(desk) = self.open_desk() else {
            return;
        };
        self.focus.hovered = None;
        self.suggestions.sheet = Some(Sheet {
            desk,
            base,
            find: Draft::default(),
            focus: None,
            pressed: None,
            scroll: 0,
        });
        self.ask_for_bots(true);
    }
    /// The open sheet, while the composer it was opened from is on screen: a
    /// thread may go from under it.
    pub(super) fn command_sheet(&self) -> Option<&Sheet> {
        let sheet = self.suggestions.sheet.as_ref()?;
        self.on_screen(&sheet.desk).then_some(sheet)
    }
    /// The tiles, then the groups. Formatting is among what concerns the
    /// message, and so is what adds to one without a tile of its own.
    fn sheet_items(&self, sheet: &Sheet) -> Vec<Item> {
        let offered = |what: &What| self.command_offered(what, &sheet.base.text);
        let of = |group: Option<Group>, list: &[What]| -> Vec<Item> {
            let entries = list.iter().filter_map(offered);
            let item = |entry| Item {
                group,
                entry: Some(entry),
            };
            entries.map(item).collect()
        };
        let tiles = [What::File, What::Poll, What::Event, What::Schedule];
        let mut items = of(None, &tiles);
        let message = Some(Group::Message);
        items.extend(of(message, &[What::Code, What::Gif]));
        items.push(Item {
            group: message,
            entry: None,
        });
        items.extend(of(message, &[What::Spoiler]));
        let server = [What::Pinned, What::Status, What::Kick, What::Ban];
        items.extend(of(Some(Group::Server), &server));
        let bots = self.suggestions.bots.iter().cloned();
        let bots: Vec<_> = bots.map(What::Bot).collect();
        items.extend(of(Some(Group::Bots), &bots));
        let query = check::fold(sheet.find.body.trim());
        items.retain(|item| item.found(&query));
        items
    }
    fn sheet_laid(&self, sheet: &Sheet) -> Laid {
        let (w, h) = (self.geometry.w, self.geometry.h);
        let wide = w.min(WIDE);
        let items = self.sheet_items(sheet);
        // The tiles share the row however many there are.
        let tiles = items.iter().filter(|i| i.group.is_none()).count() as i32;
        let inner = wide as i32 - 2 * (SIDE + 6);
        let across = ((inner + GAP) / (TILE + GAP)).clamp(1, tiles.max(1));
        // A tile's left edge and the next one's: the row is shared out to
        // the fraction, and words are measured in whole pixels, rounded up.
        let left = |column: i32| (column * (inner + GAP) + across / 2) / across;
        let room = ((inner + GAP + across - 1) / across - GAP - 10).max(1) as u32;
        let named = items.iter().filter(|i| i.group.is_none());
        let lines = named
            .map(|i| TILE_FACE.line_count(i.label(), room))
            .max()
            .unwrap_or(1);
        let tile = (2 + 20 + 36 + 6 + 21 * lines as i32).max(TILE);
        let (mut y, mut group) = (0, None);
        let mut captions = Vec::new();
        let mut placed = Vec::with_capacity(items.len());
        if tiles > 0 {
            let rows = (tiles + across - 1) / across;
            y = 4 + rows * (tile + GAP) - GAP + 8;
        }
        for (i, item) in items.into_iter().enumerate() {
            let r = if item.group.is_none() {
                let (column, row) = (i as i32 % across, i as i32 / across);
                let wide = left(column + 1) - GAP - left(column);
                let y = 4 + row * (tile + GAP);
                Rect::new(6 + left(column), y, wide as u32, tile as u32)
            } else {
                if item.group != group {
                    group = item.group;
                    captions.extend(group.map(|group| (group, y)));
                    y += CAPTION;
                }
                y += ROW;
                let wide = wide.saturating_sub(2 * SIDE as u32);
                Rect::new(0, y - ROW, wide, ROW as u32)
            };
            placed.push((item, r));
        }
        if placed.is_empty() {
            y = EMPTY;
        }
        let around = HEAD + FOOT;
        let view = y.min((h as i32 - 48 - around).max(ROW));
        let card = Rect::new(
            (w - wide) as i32 / 2,
            h as i32 - around - view,
            wide,
            (around + view) as u32,
        );
        Laid {
            card,
            view: Rect::new(
                card.x + SIDE,
                card.y + HEAD,
                wide.saturating_sub(2 * SIDE as u32),
                view as u32,
            ),
            items: placed,
            captions,
            room,
            high: y,
        }
    }
    fn stop_in(laid: &Laid, scroll: i32, (x, y): (i32, i32)) -> Option<Stop> {
        if laid.grip().contains(x, y) {
            return Some(Stop::Grip);
        }
        if laid.find().contains(x, y) {
            return Some(Stop::Find);
        }
        if !laid.view.contains(x, y) {
            return None;
        }
        let (x, y) = (x - laid.view.x, y - laid.view.y + scroll);
        let mut items = laid.items.iter();
        let i = items.position(|(item, r)| r.contains(x, y) && !item.blocked())?;
        Some(Stop::Entry(i))
    }
    pub(super) fn sheet_stop_at(&self, at: (i32, i32)) -> Option<Stop> {
        let sheet = self.command_sheet()?;
        let laid = self.sheet_laid(sheet);
        Self::stop_in(&laid, sheet.scroll.min(laid.max()), at)
    }
    fn press_stop(&mut self, stop: Stop) {
        match stop {
            Stop::Grip => {
                self.close_sheet();
            }
            Stop::Find => {}
            Stop::Entry(i) => self.choose_entry(i),
        }
    }
    fn close_sheet(&mut self) -> Option<Sheet> {
        self.preedit.clear();
        self.suggestions.sheet.take()
    }
    /// A press is the whole choice: only what cannot run without being told
    /// something asks for it in the field. A bot's command always does,
    /// since its field says who gets it.
    fn choose_entry(&mut self, i: usize) {
        let Some(sheet) = self.close_sheet() else {
            return;
        };
        let Some(item) = self.sheet_items(&sheet).into_iter().nth(i) else {
            return;
        };
        let Some(entry) = item.entry else {
            if self.social.open {
                return self.open_talk_format();
            }
            if self.panel.reading() {
                return self.open_thread_format();
            }
            self.shell.format = true;
            return self.relayout();
        };
        let base = self.as_held(sheet.base);
        let asks = entry.args.iter().any(|arg| !arg.optional);
        if asks || matches!(entry.what, What::Bot(_)) {
            self.begin(entry, base, false)
        } else {
            self.run_command(&entry.what, &[], base)
        }
    }
    /// The sheet takes everything while it is open.
    pub(super) fn command_sheet_event(&mut self, event: &Event) -> bool {
        let Some(sheet) = self.command_sheet() else {
            return false;
        };
        let laid = self.sheet_laid(sheet);
        let scroll = sheet.scroll.min(laid.max());
        let over = self.list_pointer();
        let at = over.and_then(|at| Self::stop_in(&laid, scroll, at));
        let focus = sheet.focus;
        let Some(sheet) = &mut self.suggestions.sheet else {
            return false;
        };
        sheet.scroll = scroll;
        match event {
            Event::Move(x, y) => {
                self.pointer = Some((*x, *y));
                self.focus.hovered = None;
                if sheet.pressed == Some(Stop::Find) {
                    let to = self.clicks.drag(&sheet.typed("").under(laid.words(), *x));
                    sheet.find.pick(to);
                }
            }
            Event::Leave => self.pointer = None,
            Event::Blur => {
                sheet.pressed = None;
                self.pointer = None;
                self.preedit.clear();
            }
            Event::Down if over.is_some_and(|(x, y)| laid.card.contains(x, y)) => {
                sheet.pressed = at;
                sheet.focus = at;
                if at == Some(Stop::Find)
                    && let Some((x, _)) = over
                {
                    let to = self.clicks.press(&sheet.typed("").under(laid.words(), x));
                    sheet.find.pick(to);
                }
            }
            // The press beside it closes it and reaches nothing under it.
            Event::Down => {
                self.close_sheet();
            }
            Event::Up => {
                if let Some(pressed) = sheet.pressed.take()
                    && at == Some(pressed)
                {
                    self.press_stop(pressed);
                }
            }
            Event::Scroll(delta) => {
                let to = i64::from(scroll).saturating_add(*delta);
                sheet.scroll = to.clamp(0, laid.max().into()) as i32;
            }
            Event::Key(Key::Escape) => {
                self.close_sheet();
            }
            Event::Tab { reverse } => {
                let mut stops = vec![Stop::Grip, Stop::Find];
                let items = laid.items.iter().enumerate();
                let alive = items.filter(|(_, (item, _))| !item.blocked());
                stops.extend(alive.map(|(i, _)| Stop::Entry(i)));
                let n = stops.len();
                let now = stops.iter().position(|stop| Some(*stop) == focus);
                let next = match (now, *reverse) {
                    (Some(i), false) => (i + 1) % n,
                    (Some(i), true) => (i + n - 1) % n,
                    (None, false) => 0,
                    (None, true) => n - 1,
                };
                sheet.go_to(&laid, stops[next]);
                self.preedit.clear();
            }
            Event::Key(Key::Enter) => {
                if let Some(stop) = focus {
                    self.press_stop(stop)
                }
            }
            Event::Text(text) if text == " " && !matches!(focus, None | Some(Stop::Find)) => {
                self.press_stop(focus.unwrap_or(Stop::Grip))
            }
            // What is typed is looked for, wherever the keys are.
            Event::Text(text) => {
                let text = one_line(text);
                self.preedit.clear();
                if !text.is_empty() {
                    sheet.focus = Some(Stop::Find);
                    sheet.find.insert(&text);
                    sheet.scroll = 0;
                }
            }
            Event::Preedit(text) => {
                self.preedit.clone_from(text);
                if !text.is_empty() {
                    sheet.focus = Some(Stop::Find);
                }
            }
            Event::Key(_) | Event::Extend(_) if focus != Some(Stop::Find) => {}
            Event::Key(_) | Event::Extend(_) if !self.preedit.is_empty() => {}
            Event::Key(Key::Up | Key::Down | Key::PageUp | Key::PageDown) => {}
            Event::Key(key) | Event::Extend(key) => {
                let extend = matches!(event, Event::Extend(_));
                let before = sheet.find.body.len();
                let copied = sheet.find.key_at(Rect::default(), Hand::ONE, *key, extend);
                if sheet.find.body.len() != before {
                    sheet.scroll = 0;
                }
                if let Some(copied) = copied {
                    self.action = Some(Action::Copy(copied));
                }
            }
            _ => {}
        }
        true
    }
    /// The sheet as the web's dialog, which is all a reader is given while
    /// it is open.
    pub(crate) fn accessible_command_sheet(&self, tree: &mut Snapshot) -> bool {
        let Some(sheet) = self.command_sheet() else {
            return false;
        };
        let (laid, on) = (self.sheet_laid(sheet), |stop| sheet.focus == Some(stop));
        let mut card = Node::new(Role::Dialog);
        card.set_modal();
        card.set_label(web!("composer.commands.open"));
        tree.push(Target::Read, laid.card, card, sheet.focus.is_none());
        tree.enter();
        let grip = Target::CommandSheet(Stop::Grip);
        let close = web!("common.close");
        tree.control(grip, laid.grip(), Role::Button, close, on(Stop::Grip));
        let find = Target::CommandSheet(Stop::Find);
        let name = web!("composer.commands.search");
        tree.control(find, laid.find(), Role::SearchInput, name, on(Stop::Find))
            .set_placeholder(name);
        tree.typed(&sheet.find, Wrap::One);
        let (view, scroll) = (laid.view, sheet.scroll.min(laid.max()));
        // What is scrolled out of sight has a name and no place.
        let seen = |r: Rect| {
            Rect::new(view.x + r.x, view.y + r.y - scroll, r.width, r.height)
                .intersection(view)
                .unwrap_or(Rect::new(view.x, view.y, 0, 0))
        };
        let words = |tree: &mut Snapshot, r: Rect, text: &str| {
            let mut node = Node::new(Role::Label);
            node.set_value(text);
            tree.plain(Target::Read, seen(r), node);
        };
        let mut captions = laid.captions.iter().peekable();
        for (i, (item, r)) in laid.items.iter().enumerate() {
            if let Some((group, y)) = captions.next_if(|(group, _)| item.group == Some(*group)) {
                let r = Rect::new(0, *y, view.width, CAPTION as u32);
                words(tree, r, group.caption());
            }
            let name = match item.group {
                Some(_) => format!("{} {}", item.label(), item.detail()),
                None => item.label().to_owned(),
            };
            let stop = Stop::Entry(i);
            let target = Target::CommandSheet(stop);
            let node = tree.control(target, seen(*r), Role::Button, &name, on(stop));
            if item.blocked() {
                node.set_disabled();
            }
        }
        if laid.items.is_empty() {
            let r = Rect::new(0, 0, view.width, EMPTY as u32);
            words(tree, r, web!("composer.commands.none"));
        }
        true
    }
    /// A reader moved to a stop of the sheet; the Enter that follows takes it.
    pub(crate) fn focus_command_sheet(&mut self, stop: Stop) -> bool {
        let Some(sheet) = self.command_sheet() else {
            return false;
        };
        let laid = self.sheet_laid(sheet);
        if let Stop::Entry(i) = stop
            && laid.items.get(i).is_none_or(|(item, _)| item.blocked())
        {
            return false;
        }
        if let Some(sheet) = &mut self.suggestions.sheet {
            sheet.go_to(&laid, stop);
        }
        true
    }
    pub(super) fn sheet_ime(&self) -> Option<(i32, i32)> {
        let sheet = self.command_sheet()?;
        let typed = sheet.typed(&self.preedit);
        (sheet.focus == Some(Stop::Find)).then(|| typed.place(self.sheet_laid(sheet).words()))
    }
    pub(crate) fn paint_command_sheet(&self, s: &mut Surface) {
        let Some(sheet) = self.command_sheet() else {
            return;
        };
        let tones = &self.appearance.tones;
        let laid = self.sheet_laid(sheet);
        s.fill(
            Rect::new(0, 0, self.geometry.w, self.geometry.h),
            tones.scrim,
        );
        let pose = s.play("command.sheet", (), &RISE.calm(Calm::None));
        s.group(pose, laid.card, |s| {
            // The ground goes on under the window's edge, so only the top
            // corners are round.
            let card = laid.card;
            let ground = Rect::new(card.x, card.y, card.width, card.height + 18);
            s.shadow(ground, 18, 8, 24, tones.elev_drawer);
            s.rounded(ground, 18, tones.surface_pop);
            s.with_clip(Rect::new(card.x, card.y, card.width, 6), |s| {
                s.border(ground, 18, 1, tones.line_subtle)
            });
            let grip = laid.grip();
            let mark = Rect::new(grip.x + 14, grip.y + 10, 36, 4);
            s.rounded(mark, 2, tones.line_strong);
            self.ring_stop(s, sheet, Stop::Grip, grip, 6);
            self.paint_sheet_find(s, sheet, &laid);
            self.paint_sheet_items(s, sheet, &laid);
        })
    }
    fn ring_stop(&self, s: &mut Surface, sheet: &Sheet, stop: Stop, r: Rect, radius: u32) {
        // A press leaves no ring, as `:focus-visible` has it.
        if sheet.focus == Some(stop) && sheet.pressed.is_none() {
            s.border(r, radius, 2, LILAC)
        }
    }
    fn paint_sheet_find(&self, s: &mut Surface, sheet: &Sheet, laid: &Laid) {
        let tones = &self.appearance.tones;
        let (r, keys) = (laid.find(), sheet.focus == Some(Stop::Find));
        s.rounded(r, 10, FIELD);
        let edge = if keys {
            tones.line_strong
        } else {
            tones.line_subtle
        };
        s.border(r, 10, 1, edge);
        icon(s, "search", r.x + 13, r.y + 13, 18, DIM);
        let typed = sheet.typed(if keys { &self.preedit } else { "" });
        let lit = keys && self.caret_lit(s);
        let hint = web!("composer.commands.search");
        typed.paint(s, laid.words(), hint, keys, lit);
    }
    fn paint_sheet_items(&self, s: &mut Surface, sheet: &Sheet, laid: &Laid) {
        let view = laid.view;
        let scroll = sheet.scroll.min(laid.max());
        s.with_clip(view, |s| {
            for &(group, y) in &laid.captions {
                let y = LineBox::centred(12, view.y + y - scroll + 8, 19);
                Face::new(12, 600).draw(s, view.x + 10, y, group.caption(), DIM);
            }
            for (i, (item, r)) in laid.items.iter().enumerate() {
                let r = Rect::new(view.x + r.x, view.y + r.y - scroll, r.width, r.height);
                if r.intersection(view).is_none() {
                    continue;
                }
                let held = sheet.pressed == Some(Stop::Entry(i));
                let pose = Pose::faded(if item.blocked() { 0.5 } else { 1. });
                s.group(pose, r, |s| {
                    if item.group.is_none() {
                        self.paint_tile(s, item, r, laid.room, held)
                    } else {
                        item.paint(s, r, held)
                    }
                });
                let radius = if item.group.is_none() { 14 } else { 10 };
                self.ring_stop(s, sheet, Stop::Entry(i), r, radius);
            }
            if laid.items.is_empty() {
                let face = Face::new(13, 400);
                let words = web!("composer.commands.none");
                let y = LineBox::centred(13, view.y + 20, 21);
                face.draw_run(s, pen_amid(view, face, words), y, words, DIM);
            }
        });
        scroll_mark(s, view, laid.max() + view.height as i32, scroll);
    }
    fn paint_tile(&self, s: &mut Surface, item: &Item, r: Rect, room: u32, held: bool) {
        s.rounded(r, 14, if held { OVER } else { FIELD });
        s.border(r, 14, 1, self.appearance.tones.line_subtle);
        let lines: Vec<_> = TILE_FACE.wrap(item.label(), room).collect();
        let high = 36 + 6 + 21 * lines.len() as i32;
        let mut y = r.y + (r.height as i32 - high) / 2;
        let tile = Rect::new(r.x + (r.width as i32 - 36) / 2, y, 36, 36);
        s.rounded(tile, 10, OVER);
        icon_tile(s, tile, item.icon(), OVER, BODY);
        y += 42;
        for line in lines {
            let left = pen_amid(r, TILE_FACE, line);
            TILE_FACE.draw_run(s, left, LineBox::centred(13, y, 21), line, INK);
            y += 21;
        }
    }
}
impl Item {
    /// `.sheetRow`: the label, and the command as one would type it.
    fn paint(&self, s: &mut Surface, r: Rect, held: bool) {
        if held {
            s.rounded(r, 10, OVER);
        }
        let tile = Rect::new(r.x + 10, r.y + 10, 32, 32);
        icon_tile(s, tile, self.icon(), OVER, BODY);
        let (title, small) = (Face::new(15, 550), Face::new(13, 400));
        let x = tile.x + 44;
        let end = r.x + r.width as i32 - 10;
        let label = shell::ellipsize_face(self.label(), title, (end - x).max(0) as u32);
        title.draw(s, x, LineBox::centred(15, r.y, r.height), &label, INK);
        let left = 64 * i64::from(x + 12) + title.run_advance(&label) as i64;
        let y = r.y + centred(13, r.height);
        view::label_run(s, left, y, end, &self.detail(), small, DIM);
    }
}
