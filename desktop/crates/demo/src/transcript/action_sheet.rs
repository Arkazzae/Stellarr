//! `MessageActionSheet`: under 768 px the toolbar's actions with their
//! names, in a sheet at the window's foot that the message's dots open. It
//! takes every input while it is open. An action closes it first, so that
//! what the action opens of its own does so on a clear screen.
//!
//! The web lists the channel's actions over a private message too, where
//! none of them does anything. Here its sheet holds what the message menu
//! offers there: saving its file and copying.
use super::menu::Item;
use super::*;
use crate::social::PrivateId;
use stellarr_ui::motion::{BASE, Calm, Keyframes, Pose, STANDARD};
use stellarr_ui::text::{Face, LineBox};

/// `.msg-action-layer`'s padding, which the sheet keeps to the window.
const SIDE: i32 = 12;
/// `.msg-action-sheet`: its widest, and its border and padding.
const WIDEST: i32 = 420;
const INSIDE: i32 = 7;
/// `.msg-action-head`, as tall as the cross in it.
const HEAD: i32 = 44;
/// `.msg-action-item`.
const ITEM: i32 = 48;
/// Under the last action.
const FOOT: i32 = 2;
/// `msgActionsIn`.
const IN: Keyframes<Pose> = Keyframes::new(
    BASE.ms,
    STANDARD,
    Pose::REST,
    &[(0., Pose::faded(0.).moved(0., 10.)), (1., Pose::REST)],
)
.calm(Calm::None);

/// The message a sheet is about. A private one goes by an id that no action
/// of the channel's takes.
#[derive(Clone)]
enum About {
    Room(String, Source),
    Private(PrivateId),
}
/// What a row of the sheet does: a button of the toolbar, or an entry of a
/// private message's menu.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Choice {
    Act(Button),
    Offer(Item),
}
impl Choice {
    fn label(self, pinned: bool) -> &'static str {
        match self {
            Choice::Act(button) => button.sheet_label(pinned),
            Choice::Offer(item) => item.label(),
        }
    }
    fn icon(self) -> &'static str {
        match self {
            Choice::Act(button) => button.sheet_icon(),
            Choice::Offer(item) => item.icon(),
        }
    }
}

pub(crate) struct ActionSheet {
    about: About,
    /// The stop with the keyboard: the cross, then each action.
    focus: usize,
    down: Option<usize>,
    /// How far actions that do not fit are scrolled up.
    scroll: i32,
}
struct Laid {
    card: Rect,
    list: Rect,
    /// The cross, then each action's row.
    stops: Vec<Rect>,
    actions: Vec<Choice>,
}
/// A stop for readers: where it is, its name, whether it is a pressed
/// toggle and whether it has the keyboard.
pub(crate) type SheetStop = (Rect, &'static str, Option<bool>, bool);

impl Button {
    fn sheet_label(self, pinned: bool) -> &'static str {
        match self {
            Button::Quick(_) | Button::Pick => web!("message.action.chooseReaction"),
            Button::Reply => web!("message.action.reply"),
            Button::Thread => web!("message.action.thread"),
            Button::Edit => web!("message.action.edit"),
            Button::Pin if pinned => web!("message.action.unpin"),
            Button::Pin => web!("message.action.pin"),
            Button::Delete => web!("message.action.delete"),
        }
    }
    fn sheet_icon(self) -> &'static str {
        match self {
            Button::Quick(_) | Button::Pick => "smiley",
            Button::Reply => "reply",
            Button::Thread => "thread",
            Button::Edit => "edit",
            Button::Pin => "pin",
            Button::Delete => "trash",
        }
    }
}

impl ChatScene {
    /// The sheet of row `i`, from its dots.
    pub(crate) fn open_more(&mut self, i: usize) {
        if let Some(row) = self.room().messages.get(i) {
            let id = row.id(i);
            self.raise_room_sheet(id, Source::Channel)
        }
    }
    /// The sheet of message `id` of the open thread. It is already in its
    /// thread, which the sheet does not offer to open.
    pub(crate) fn open_thread_more(&mut self, id: &str) {
        self.raise_room_sheet(id.to_owned(), Source::Thread)
    }
    fn raise_room_sheet(&mut self, id: String, source: Source) {
        if !outgoing::is_outgoing(&id) {
            self.raise_action_sheet(About::Room(id, source))
        }
    }
    /// The sheet of a message of the open conversation, from its dots.
    pub(crate) fn open_private_more(&mut self, id: PrivateId) {
        if !self.private_offers(&id).is_empty() {
            self.raise_action_sheet(About::Private(id))
        }
    }
    /// What the menu of a private message offers, its first file's entries
    /// among it.
    fn private_offers(&self, id: &PrivateId) -> Vec<Item> {
        let target = self.dm_message(id);
        let entries = target.map_or_else(Vec::new, |target| self.dm_entries(&target));
        entries.into_iter().flatten().collect()
    }
    /// Whether the open sheet belongs to a message of a conversation.
    pub(crate) fn dm_sheet_open(&self) -> bool {
        let sheet = self.entries.sheet.as_ref();
        sheet.is_some_and(|sheet| matches!(sheet.about, About::Private(_)))
    }
    fn raise_action_sheet(&mut self, about: About) {
        self.entries.menu = None;
        self.close_reaction_picker(false);
        self.focus.hovered = None;
        self.entries.sheet = Some(ActionSheet {
            about,
            focus: 0,
            down: None,
            scroll: 0,
        });
    }
    /// The message the sheet is about, while it is still there.
    fn sheet_row(&self) -> Option<(&ActionSheet, &Row)> {
        let sheet = self.entries.sheet.as_ref()?;
        let row = match &sheet.about {
            About::Room(id, Source::Channel) => &self.room().messages[self.row_of(id)?],
            About::Room(id, Source::Thread) => self.thread_message(id)?,
            About::Private(id) => self.private_said(id)?.1,
        };
        Some((sheet, row))
    }
    /// Whether the open sheet is that of row `i` of `front`.
    pub(super) fn sheet_from(&self, front: &Front, i: usize) -> bool {
        let row = &front.messages[i];
        match self.entries.sheet.as_ref().map(|sheet| &sheet.about) {
            Some(About::Room(id, source)) => {
                let here = (*source == Source::Thread) == front.thread();
                here && !front.private() && row.has_id(id)
            }
            Some(About::Private(id)) => row.private().is_some_and(|p| p.id() == id),
            None => false,
        }
    }
    fn action_sheet_layout(&self) -> Option<Laid> {
        let (sheet, row) = self.sheet_row()?;
        let actions: Vec<_> = match &sheet.about {
            About::Room(_, source) => {
                let slots = self.toolbar_slots_for(row, *source).into_iter().flatten();
                let named = slots.filter(|b| !matches!(b, Button::Quick(_)));
                named.map(Choice::Act).collect()
            }
            About::Private(id) => {
                let offers = self.private_offers(id).into_iter();
                offers.map(Choice::Offer).collect()
            }
        };
        let (vw, vh) = (self.geometry.w as i32, self.geometry.h as i32);
        let w = WIDEST.min(vw - 2 * SIDE).max(2 * INSIDE + HEAD);
        let whole = ITEM * actions.len() as i32 + FOOT;
        let room = (vh - 2 * SIDE - 2 * INSIDE - HEAD).max(0);
        let h = 2 * INSIDE + HEAD + whole.min(room);
        let card = Rect::new((vw - w) / 2, vh - SIDE - h, w as u32, h as u32);
        let list = Rect::new(
            card.x + INSIDE,
            card.y + INSIDE + HEAD,
            (w - 2 * INSIDE) as u32,
            whole.min(room) as u32,
        );
        let scroll = sheet.scroll.clamp(0, whole - whole.min(room));
        let cross = Rect::new(
            card.x + w - INSIDE - HEAD,
            card.y + INSIDE,
            HEAD as u32,
            HEAD as u32,
        );
        let rows = (0..actions.len() as i32)
            .map(|n| Rect::new(list.x, list.y + ITEM * n - scroll, list.width, ITEM as u32));
        Some(Laid {
            card,
            list,
            stops: [cross].into_iter().chain(rows).collect(),
            actions,
        })
    }
    fn close_action_sheet(&mut self) {
        let Some(sheet) = self.entries.sheet.take() else {
            return;
        };
        // The dots take the keyboard back.
        match sheet.about {
            About::Room(id, Source::Channel) => {
                if let Some(i) = self.row_of(&id) {
                    self.focus.focused = Some(Control::More(i));
                }
            }
            About::Room(_, Source::Thread) => {}
            About::Private(id) => self.focus_private_more(id),
        }
    }
    /// Presses stop `k`: the cross, or the action after it.
    fn press_action_sheet(&mut self, k: usize, laid: &Laid) {
        let sheet = self.entries.sheet.as_ref();
        let Some(about) = sheet.map(|s| s.about.clone()) else {
            return;
        };
        self.close_action_sheet();
        let Some(&choice) = k.checked_sub(1).and_then(|n| laid.actions.get(n)) else {
            return;
        };
        match (about, choice) {
            (About::Room(id, Source::Thread), Choice::Act(button)) => {
                self.press_thread_message(&id, button)
            }
            (About::Room(id, Source::Channel), Choice::Act(button)) => {
                if let Some(i) = self.row_of(&id) {
                    self.activate(button.on_row(i))
                }
            }
            (About::Private(id), Choice::Offer(item)) => {
                if let Some(target) = self.dm_message(&id) {
                    self.run_dm_entry(item, target)
                }
            }
            _ => {}
        }
    }
    /// Puts the keyboard on stop `k` and scrolls it into view.
    fn focus_action_sheet(&mut self, k: usize, laid: &Laid) {
        let (Some(sheet), Some(r)) = (&mut self.entries.sheet, laid.stops.get(k)) else {
            return;
        };
        sheet.focus = k;
        if k > 0 {
            let now = laid.list.y - laid.stops[1].y;
            let over = laid.list.y - r.y;
            let under = r.y + ITEM - laid.list.y - laid.list.height as i32;
            sheet.scroll = now - over.max(0) + under.max(0);
        }
    }
    /// The stop under the pointer, wherever that was when the sheet came up.
    fn action_stop_at(&self, laid: &Laid) -> Option<usize> {
        let (x, y) = self.pointer.or(self.panel.pointed())?;
        let k = laid.stops.iter().position(|r| r.contains(x, y))?;
        (k == 0 || laid.list.contains(x, y)).then_some(k)
    }
    /// While the sheet is open it takes every input. Escape and a press
    /// beside it close it.
    pub(crate) fn action_sheet_event(&mut self, e: &Event) -> bool {
        if self.entries.sheet.is_none() {
            return false;
        }
        let Some(laid) = self.action_sheet_layout() else {
            // Its message is gone.
            self.entries.sheet = None;
            return false;
        };
        let at = self.action_stop_at(&laid);
        let last = laid.stops.len() - 1;
        match e {
            Event::Move(x, y) => {
                self.pointer = Some((*x, *y));
                self.panel.point(*x, *y);
            }
            Event::Leave => {
                self.pointer = None;
                self.panel.unpoint()
            }
            Event::Down => {
                let beside = self.pointer.is_some_and(|(x, y)| !laid.card.contains(x, y));
                if beside {
                    self.close_action_sheet();
                } else if let Some(sheet) = &mut self.entries.sheet {
                    sheet.down = at;
                    sheet.focus = sheet.down.unwrap_or(sheet.focus);
                }
            }
            Event::Up => {
                let down = self.entries.sheet.as_mut().and_then(|s| s.down.take());
                if let Some(k) = at
                    && down == Some(k)
                {
                    self.press_action_sheet(k, &laid);
                }
            }
            Event::Scroll(by) => {
                let most = laid.stops[last].y + ITEM + FOOT - laid.list.y;
                if let Some(sheet) = &mut self.entries.sheet {
                    let now = laid.list.y - laid.stops[last.min(1)].y;
                    let most = (now + most - laid.list.height as i32).max(0);
                    sheet.scroll = (now + *by as i32).clamp(0, most);
                }
            }
            Event::Tab { reverse } => {
                let now = self.entries.sheet.as_ref().map_or(0, |s| s.focus);
                let to = match (reverse, now) {
                    (true, 0) => last,
                    (true, k) => k - 1,
                    (false, k) => (k + 1) % (last + 1),
                };
                self.focus_action_sheet(to, &laid);
            }
            Event::Key(Key::Enter) => self.press_focused_action(&laid),
            Event::Text(t) if t == " " => self.press_focused_action(&laid),
            Event::Key(Key::Escape) => self.close_action_sheet(),
            _ => {}
        }
        true
    }
    fn press_focused_action(&mut self, laid: &Laid) {
        let k = self.entries.sheet.as_ref().map_or(0, |s| s.focus);
        self.press_action_sheet(k, laid)
    }
    /// The sheet over the dimmed scene.
    pub(super) fn paint_action_sheet(&self, s: &mut Surface) {
        let (Some(laid), Some((sheet, row))) = (self.action_sheet_layout(), self.sheet_row())
        else {
            return;
        };
        let tones = &self.appearance.tones;
        let g = &self.geometry;
        s.fill(Rect::new(0, 0, g.w, g.h), tones.scrim);
        let (card, cross) = (laid.card, laid.stops[0]);
        // A finger leaves no pointer behind.
        let under = self.action_stop_at(&laid).filter(|_| !self.shell.coarse);
        let id = match &sheet.about {
            About::Room(id, _) => id,
            About::Private(id) => id.text(),
        };
        let pose = s.play("msg-actions", id, &IN);
        s.group(pose, card, |s| {
            s.shadow(card, 14, 8, 24, tones.elev_drawer);
            s.rounded(card, 14, tones.surface_pop);
            s.border(card, 14, 1, LINE);
            view::label_face(
                s,
                card.x + INSIDE + 10,
                LineBox::centred(13, cross.y, HEAD as u32),
                cross.x - 8,
                web!("message.actions"),
                Face::new(13, 650),
                BODY,
            );
            let hot = |k: usize| under == Some(k);
            if hot(0) {
                s.rounded(cross, 6, OVER);
            }
            let ink = if hot(0) { INK } else { DIM };
            icon(s, "x", cross.x + 13, cross.y + 13, 18, ink);
            if sheet.focus == 0 {
                self.rail_focus_ring(s, cross, 6, 2, false);
            }
            s.with_clip(laid.list, |s| {
                for (n, &b) in laid.actions.iter().enumerate() {
                    let r = laid.stops[n + 1];
                    let hot = hot(n + 1);
                    let (ground, ink) = match b {
                        Choice::Act(Button::Pin) if row.pinned() => (SOFT, LILAC),
                        Choice::Act(Button::Delete) if hot => (OVER, RED),
                        Choice::Act(Button::Delete) => (Color::default(), RED),
                        _ if hot => (OVER, INK),
                        _ => (Color::default(), BODY),
                    };
                    s.rounded(r, 6, ground);
                    let mark = if hot { ink } else { DIM };
                    icon(s, b.icon(), r.x + 12, r.y + 15, 18, mark);
                    let label = b.label(row.pinned());
                    let end = r.x + r.width as i32 - 12;
                    let y = LineBox::centred(14, r.y, r.height);
                    view::label(s, r.x + 42, y, end, label, 14, ink);
                    if sheet.focus == n + 1 {
                        self.rail_focus_ring(s, r, 6, 2, false);
                    }
                }
            });
        });
    }
    /// The open sheet for readers: its card, the cross and its actions.
    pub(crate) fn action_sheet_nodes(&self) -> Option<(Rect, Vec<SheetStop>)> {
        let laid = self.action_sheet_layout()?;
        let (sheet, row) = self.sheet_row()?;
        let pinned = row.pinned();
        let stops = laid.stops.iter().enumerate().map(|(k, &r)| {
            let choice = k.checked_sub(1).map(|n| laid.actions[n]);
            let name = choice.map_or(web!("common.close"), |c| c.label(pinned));
            let pressed = (choice == Some(Choice::Act(Button::Pin))).then_some(pinned);
            (r, name, pressed, sheet.focus == k)
        });
        Some((laid.card, stops.collect()))
    }
    /// Presses the action called `name` with the pointer.
    #[cfg(test)]
    pub(crate) fn press_sheet_action(&mut self, name: &str) {
        let (_, stops) = self.action_sheet_nodes().expect("the sheet");
        let (r, ..) = stops.into_iter().find(|s| s.1 == name).expect(name);
        self.event(Event::Move(r.x + 5, r.y + 5), 0);
        self.event(Event::Down, 0);
        self.event(Event::Up, 0);
    }
    /// A reader moving to stop `k`.
    pub(crate) fn action_sheet_focus(&mut self, k: usize) -> bool {
        let Some(laid) = self.action_sheet_layout() else {
            return false;
        };
        let there = k < laid.stops.len();
        if there {
            self.focus_action_sheet(k, &laid);
        }
        there
    }
}
