//! `.msg-toolbar`: the pill that hangs over a message's top-right corner
//! while the pointer or focus is on it, and the reaction picker it raises.
//! It fades in and rises 4 px over `--dur-fast`, and the one the pointer
//! left fades out the same way without taking the pointer.
use super::*;
use crate::shell::fade;
use stellarr_ui::{animation::Handoff, icons::draw as icon};

/// `.tb`: a round 28 px button.
const BUTTON: u32 = 28;
/// Between the buttons.
const GAP: i32 = 2;
/// `.tb-sep`: one pixel with three either side.
const RULE: i32 = 7;
/// The pill's one pixel border and 8 px inside it across.
const INSIDE: i32 = 9;
/// 4 px inside it down, the button, and the border: 38 px.
const TALL: u32 = 38;
/// `.msg-actions` hangs 17 px over the entry's top.
const RISE: i32 = 17;
/// `ROOM_BELOW`: under this much room the picker opens upwards.
const ROOM_BELOW: i32 = 460;
/// `--dur-fast`, the toolbar's opacity and rise.
const FADE_MS: u64 = 90;
/// `translateY(4px)`: where it rises from and sinks back to.
const DROP: i32 = 4;

/// A toolbar by its channel and its message's ID.
pub(crate) type BarKey = (usize, String);
/// The toolbar shown and the one before it, as the last tick saw them.
pub(super) struct ToolbarFade {
    fade: Handoff<BarKey>,
    shown: Option<BarKey>,
    left: Option<BarKey>,
}
impl Default for ToolbarFade {
    fn default() -> Self {
        Self {
            fade: Handoff::new(FADE_MS),
            shown: None,
            left: None,
        }
    }
}
impl ToolbarFade {
    /// Follows the toolbar from message to message; true while one is
    /// still fading. Reduced motion shows and hides it at once.
    fn follow(&mut self, key: Option<BarKey>, now: u64, reduce: bool) -> bool {
        if key != self.shown {
            self.left = std::mem::replace(&mut self.shown, key.clone());
        }
        let awake = self.fade.follow(key.as_ref(), now);
        if reduce {
            self.fade.finish();
            return false;
        }
        awake
    }
    /// How far the toolbar of `key` has come in, out of 255. The one
    /// `shown` now, which the fade has not met yet in a frame drawn without
    /// a tick, is fully there.
    fn level(&self, key: &BarKey, shown: bool) -> u8 {
        if shown && self.shown.as_ref() != Some(key) {
            return 255;
        }
        (self.fade.level(key).clamp(0.0, 1.0) * 255.0).round() as u8
    }
    /// The toolbar the pointer left, while it is still going out.
    fn leaving(&self) -> Option<&BarKey> {
        self.left.as_ref().filter(|key| self.fade.level(key) > 0.0)
    }
}

/// A toolbar's button, in whichever transcript it hangs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Button {
    Quick(u8),
    Pick,
    Reply,
    Thread,
    Edit,
    Pin,
    Delete,
}
impl Button {
    /// The channel's control for this button on row `i`.
    fn on_row(self, i: usize) -> Control {
        match self {
            Button::Quick(k) => Control::Quick(i, k),
            Button::Pick => Control::Pick(i),
            Button::Reply => Control::Reply(i),
            Button::Thread => Control::Thread(i),
            Button::Edit => Control::Edit(i),
            Button::Pin => Control::Pin(i),
            Button::Delete => Control::Delete(i),
        }
    }
}

/// The area in which the shared emoji grid takes the place `r`.
pub(crate) fn picker_area_of(r: Rect) -> Rect {
    if r.width >= 392 {
        Rect::new(r.x - 148, r.y - 14, 560, r.height + 80)
    } else {
        Rect::new(r.x - 12, r.y - 12, r.width + 24, r.height + 24)
    }
}
/// The pill over `entry`'s top-right corner for these slots, and each
/// button in it; `None` slots are the rule.
pub(crate) fn bar_layout(entry: Rect, slots: &[Option<Button>]) -> (Rect, Vec<(Button, Rect)>) {
    let inner: i32 = slots
        .iter()
        .map(|s| if s.is_some() { BUTTON as i32 } else { RULE })
        .sum::<i32>()
        + GAP * (slots.len() as i32 - 1);
    let w = 2 * INSIDE + inner;
    let bar = Rect::new(
        entry.x + entry.width as i32 - w,
        entry.y - RISE,
        w as u32,
        TALL,
    );
    let mut x = bar.x + INSIDE;
    let y = bar.y + 5;
    let mut buttons = vec![];
    for slot in slots {
        match slot {
            Some(b) => {
                buttons.push((*b, Rect::new(x, y, BUTTON, BUTTON)));
                x += BUTTON as i32 + GAP;
            }
            None => x += RULE + GAP,
        }
    }
    (bar, buttons)
}

/// The quick row for these recents, newest first, then the common three.
/// A recent server emoji counts while the server still has it.
pub(super) fn quick_for(recent: &[String], has: impl Fn(&str) -> bool) -> Vec<String> {
    let mut row: Vec<String> = Vec::with_capacity(3);
    for e in recent.iter().map(String::as_str).chain(QUICK) {
        if row.len() == 3 {
            break;
        }
        if custom_code(e).is_some_and(|code| !has(code)) || row.iter().any(|r| r == e) {
            continue;
        }
        row.push(e.to_owned());
    }
    row
}
/// `keepPlaces`: the same emoji stay where they were, so a second press
/// meant to take a reaction back lands on the same one.
pub(super) fn keep_places(next: Vec<String>, previous: &[String]) -> Vec<String> {
    let same = next.len() == previous.len() && previous.iter().all(|p| next.contains(p));
    if same { previous.to_vec() } else { next }
}

impl ChatScene {
    pub(crate) fn quick_reactions(&self) -> Vec<String> {
        let next = quick_for(&self.entries.recent, |code| {
            self.images.emoji.contains_key(code)
        });
        keep_places(next, &self.entries.quick)
    }
    /// What this device picked last, newest first.
    pub(crate) fn recent_emoji(&self) -> &[String] {
        &self.entries.recent
    }
    /// Counts `emoji` as just used, from a reaction or from any picker, as
    /// the web's `pushRecentEmoji` does.
    pub(crate) fn remember_emoji(&mut self, emoji: &str) {
        let recent = &mut self.entries.recent;
        recent.retain(|e| e != emoji);
        recent.insert(0, emoji.to_owned());
        recent.truncate(RECENT);
        self.share_recents();
        if let Some(file) = &self.entries.recent_file {
            // One that cannot be written still holds until the app quits.
            let _ = stellarr_client::recent_reactions::keep(file, &self.entries.recent);
        }
    }
    /// The quick row and the pickers' next openings follow the recents.
    fn share_recents(&mut self) {
        self.entries.quick = self.quick_reactions();
        self.entries.picker.recent(&self.entries.recent);
        self.emoji.recent(&self.entries.recent);
    }
    /// Keeps the recent reactions in `file` from now on, starting from
    /// the list it holds, as the web keeps them in the browser.
    pub fn recent_reactions(&mut self, file: Option<std::path::PathBuf>) {
        if let Some(path) = &file {
            self.entries.recent = stellarr_client::recent_reactions::read(path);
            self.share_recents();
        }
        self.entries.recent_file = file;
    }
    /// The toolbar's buttons for `row` of `source` in order; `None` is the
    /// rule between the reactions and the actions. Refused actions are
    /// left out, and so is opening the thread a thread's message is
    /// already in.
    pub(crate) fn toolbar_slots_for(&self, row: &Row, source: Source) -> Vec<Option<Button>> {
        let v = self.viewer_of(row);
        let threads = source == Source::Channel && row.wire().is_some();
        let mut out = vec![];
        if v.react {
            let n = self.quick_reactions().len();
            out.extend((0..n).map(|k| Some(Button::Quick(k as u8))));
        }
        out.extend([Some(Button::Pick), None, Some(Button::Reply)]);
        out.extend(
            [
                threads.then_some(Button::Thread),
                v.edit().then_some(Button::Edit),
                v.pin().then_some(Button::Pin),
                v.delete().then_some(Button::Delete),
            ]
            .into_iter()
            .flatten()
            .map(Some),
        );
        out
    }
    /// Row `i`'s pill and its buttons; none on a phone.
    fn toolbar_layout(&self, i: usize) -> Option<(Rect, Vec<(Button, Rect)>)> {
        if self.geometry.compact_actions {
            return None;
        }
        let row = (self.room().messages.get(i)).filter(|row| !row.outgoing())?;
        let slots = self.toolbar_slots_for(row, Source::Channel);
        Some(bar_layout(self.entry_rect(i), &slots))
    }
    pub(crate) fn toolbar_rect(&self, i: usize) -> Option<Rect> {
        self.toolbar_layout(i).map(|(bar, _)| bar)
    }
    pub(crate) fn toolbar_buttons(&self, i: usize) -> Vec<(Control, Rect)> {
        self.toolbar_layout(i)
            .map_or_else(Vec::new, |(_, buttons)| {
                buttons.into_iter().map(|(b, r)| (b.on_row(i), r)).collect()
            })
    }
    /// Whether the button shows its state on `row`: your reaction, the
    /// pin, the open picker (`.tb.on`).
    fn button_on(&self, row: &Row, b: Button) -> bool {
        match b {
            Button::Quick(k) => self
                .quick_reactions()
                .get(usize::from(k))
                .is_some_and(|e| row.reactions().any(|(r, _, mine)| mine && r == e)),
            Button::Pin => row.pinned(),
            Button::Pick => self.entries.picking.is_some(),
            _ => false,
        }
    }
    pub(crate) fn toolbar_label(&self, c: Control) -> Option<String> {
        Some(match c {
            Control::Quick(_, k) => {
                let quick = self.quick_reactions();
                let emoji = quick.get(usize::from(k))?;
                tr_fmt!("Zareaguj: {}", "React: {}", "Reagieren: {}", emoji)
            }
            Control::Pick(_) => web!("message.action.chooseReaction").into(),
            Control::Reply(_) => web!("message.action.reply").into(),
            Control::Thread(_) => web!("message.action.thread").into(),
            Control::Edit(_) => web!("message.action.edit").into(),
            Control::Pin(i) if self.room().messages.get(i).is_some_and(Row::pinned) => {
                web!("message.action.unpin").into()
            }
            Control::Pin(_) => web!("message.action.pin").into(),
            Control::Delete(_) => web!("message.action.delete").into(),
            Control::Bar(_) => web!("message.actions").into(),
            _ => return None,
        })
    }
    /// The shown toolbar's key: its channel and its message's ID.
    fn toolbar_key(&self, i: usize) -> BarKey {
        (self.active, self.room().messages[i].id(i))
    }
    /// Follows the toolbars from message to message, the channel's and
    /// the thread's; true while one is still fading. Reduced motion shows
    /// and hides them at once.
    pub(crate) fn toolbar_tick(&mut self, now: u64) -> bool {
        let key = self.toolbar_row().map(|i| self.toolbar_key(i));
        let thread = self.thread_bar_key();
        let reduce = self.images.reduce;
        let channel = self.entries.bar.follow(key, now, reduce);
        self.entries.thread_bar.follow(thread, now, reduce) | channel
    }
    /// How far row `i`'s toolbar has come in, out of 255.
    pub(crate) fn toolbar_level(&self, i: usize) -> u8 {
        let shown = self.toolbar_row() == Some(i);
        self.entries.bar.level(&self.toolbar_key(i), shown)
    }
    /// How far the thread's toolbar of `key` has come in, out of 255.
    pub(crate) fn thread_bar_level(&self, key: &BarKey, shown: bool) -> u8 {
        self.entries.thread_bar.level(key, shown)
    }
    /// The thread's toolbar the pointer left, while it is still going out.
    pub(crate) fn thread_bar_leaving(&self) -> Option<&BarKey> {
        self.entries.thread_bar.leaving()
    }
    /// The pill on the web's drawer shadow, its buttons muted until the
    /// pointer brings the raised wash and the text colour. The toolbar
    /// the pointer left goes out under the one it came to.
    pub(super) fn paint_toolbar(&self, s: &mut Surface) {
        let shown = self.toolbar_row();
        let leaving = self
            .entries
            .bar
            .leaving()
            .filter(|key| key.0 == self.active)
            .and_then(|(_, id)| self.row_of(id))
            .filter(|&j| Some(j) != shown);
        for (i, live) in [(leaving, false), (shown, true)] {
            if let Some(i) = i
                && let Some((bar, buttons)) = self.toolbar_layout(i)
            {
                let row = &self.room().messages[i];
                let look: &dyn Fn(Button) -> (bool, bool) = &|b: Button| {
                    let c = b.on_row(i);
                    (self.focus.hovered == Some(c), self.focus.focused == Some(c))
                };
                let at = (bar, buttons.as_slice());
                let level = self.toolbar_level(i);
                let clip = self.geometry.viewport;
                self.paint_message_bar(s, clip, at, row, level, live.then_some(look));
            }
        }
    }
    /// A toolbar at `level` over `row`, clipped to `clip`. Only the live
    /// one, which `look` comes with, shows the pointer and the keyboard on
    /// its buttons and the open picker.
    pub(crate) fn paint_message_bar(
        &self,
        s: &mut Surface,
        clip: Rect,
        (mut bar, buttons): (Rect, &[(Button, Rect)]),
        row: &Row,
        level: u8,
        look: Option<&dyn Fn(Button) -> (bool, bool)>,
    ) {
        if level == 0 {
            return;
        }
        let live = look.is_some();
        let drop = (DROP * i32::from(255 - level) + 127) / 255;
        bar.y += drop;
        let tone = |c: Color| match level {
            255 => c,
            _ => fade(self.rail_tone(c), level),
        };
        s.with_clip(clip, |s| {
            self.rail_pop_shadow(s, bar, TALL / 2, level);
            s.rounded(bar, TALL / 2, tone(PANEL));
            s.border(bar, TALL / 2, 1, tone(LINE));
            let mut last = None::<Rect>;
            for &(c, mut r) in buttons {
                r.y += drop;
                if let Some(p) = last
                    && c == Button::Reply
                {
                    let mid = p.x + p.width as i32 + GAP + 3;
                    s.fill(Rect::new(mid, bar.y + 11, 1, 16), tone(LINE));
                }
                last = Some(r);
                let (hot, ring) = look.map_or((false, false), |look| look(c));
                let on = self.button_on(row, c) && (live || c != Button::Pick);
                if on {
                    s.rounded(r, BUTTON / 2, tone(SOFT));
                } else if hot {
                    s.rounded(r, BUTTON / 2, tone(OVER));
                }
                if ring {
                    self.rail_focus_ring(s, r, BUTTON / 2, 0, false);
                }
                let ink = tone(match c {
                    _ if on => LILAC,
                    Button::Delete if hot => RED,
                    _ if hot => INK,
                    _ => BODY,
                });
                let mid = (r.x + r.width as i32 / 2, r.y + r.height as i32 / 2);
                match c {
                    // Colour emoji take no opacity: they come with the
                    // pill's second half and go with its first.
                    Button::Quick(..) if level < 128 => {}
                    Button::Quick(k) => {
                        let quick = self.quick_reactions();
                        let Some(emoji) = quick.get(usize::from(k)) else {
                            continue;
                        };
                        // `.tb.emo:hover` grows the emoji by a fifth.
                        let size = if hot { 18 } else { 15 };
                        if custom_code(emoji).is_some() {
                            let side = if hot { 19 } else { 16 };
                            let cell = Rect::new(
                                mid.0 - side / 2,
                                mid.1 - side / 2,
                                side as u32,
                                side as u32,
                            );
                            if !images::draw_emoji(s, &self.images.emoji, emoji, cell) {
                                s.rounded(cell, 4, tone(OVER));
                            }
                        } else {
                            let w = width(emoji, size) as i32;
                            draw(
                                s,
                                mid.0 - w / 2,
                                mid.1 - size as i32 / 2 - 2,
                                emoji,
                                size,
                                tone(INK),
                            );
                        }
                    }
                    _ => {
                        let (name, size) = match c {
                            Button::Pick => ("smiley", 15),
                            Button::Reply => ("reply", 15),
                            Button::Thread => ("thread", 15),
                            Button::Edit => ("edit", 15),
                            Button::Pin => ("pin", 17),
                            _ => ("trash", 15),
                        };
                        let half = size as i32 / 2;
                        icon(s, name, mid.0 - half, mid.1 - half, size, ink);
                    }
                }
            }
        });
    }

    /// The picker is up and takes every key.
    pub(crate) fn reaction_picker_open(&self) -> bool {
        self.entries.picking.is_some()
    }
    /// The picker's panel: right-aligned to the toolbar, 6 px under it, or
    /// over it when the window's bottom is close (`placeReactionPopover`).
    fn reaction_picker_rect(&self) -> Option<Rect> {
        let p = self.entries.picking.as_ref()?;
        let (vw, vh) = (self.geometry.w as i32, self.geometry.h as i32);
        let w = (vw - 32).clamp(1, 392);
        let h = (vh - 124).clamp(1, 438);
        let a = p.anchor;
        let right = (a.x + a.width as i32).min(vw - 8);
        let x = (right - w).max(8);
        let below = a.y + a.height as i32;
        let y = if vh - below < ROOM_BELOW {
            (a.y - 6 - h).max(8)
        } else {
            below + 6
        };
        Some(Rect::new(x, y, w as u32, h as u32))
    }
    /// The area the shared emoji grid lays itself out in, chosen so the
    /// grid lands on `reaction_picker_rect`.
    fn reaction_picker_area(&self) -> Option<Rect> {
        self.reaction_picker_rect().map(picker_area_of)
    }
    pub(crate) fn open_reaction_picker(&mut self, i: usize, from: Option<Control>) {
        let Some(row) = self.room().messages.get(i) else {
            return;
        };
        let id = row.id(i);
        let anchor = self
            .more_rect(i)
            .or_else(|| self.toolbar_rect(i))
            .unwrap_or_else(|| self.entry_rect(i));
        self.raise_reaction_picker(Picking {
            id,
            source: Source::Channel,
            from,
            anchor,
        });
    }
    /// The smiley on the toolbar over message `id` of the open thread:
    /// opens the picker under `anchor`, or closes the one it opened.
    pub(crate) fn toggle_thread_reaction_picker(&mut self, id: &str, anchor: Rect) {
        if self.entries.picking.is_some() {
            return self.close_reaction_picker(false);
        }
        self.raise_reaction_picker(Picking {
            id: id.to_owned(),
            source: Source::Thread,
            from: None,
            anchor,
        });
    }
    fn raise_reaction_picker(&mut self, picking: Picking) {
        let mut names: Vec<String> = self.images.emoji.keys().map(|k| format!(":{k}:")).collect();
        names.sort();
        self.entries.menu = None;
        self.entries.picker.server(names);
        self.entries.picker.open();
        self.entries.picking = Some(picking);
        self.focus.hovered = None;
        if self.live.is_some() {
            // The server's list, newest, replaces the one cached here.
            self.action = Some(Action::Social(stellarr_client::social::Op::Emoji));
        }
    }
    pub(crate) fn close_reaction_picker(&mut self, restore: bool) {
        let Some(p) = self.entries.picking.take() else {
            return;
        };
        self.entries.picker.close();
        if restore && let Some(c) = p.from {
            self.focus.focused = Some(c);
        }
    }
    /// The server's emoji arrived for an open picker.
    pub(crate) fn reaction_picker_emoji(&mut self, values: &[String]) -> bool {
        if self.entries.picking.is_none() {
            return false;
        }
        self.entries.picker.server(values.to_vec());
        true
    }
    /// While the picker is open it takes the keys; a press outside it
    /// closes it and still lands, except on the button that opened it,
    /// which closes it itself.
    pub(super) fn reaction_picker_event(&mut self, e: &Event) -> bool {
        if self.entries.picking.is_none() {
            return false;
        }
        let (Some(rect), Some(area)) = (self.reaction_picker_rect(), self.reaction_picker_area())
        else {
            self.close_reaction_picker(false);
            return false;
        };
        let Some((source, id)) = self.engaged().map(|(source, id)| (source, id.to_owned())) else {
            self.close_reaction_picker(false);
            return false;
        };
        let row = match source {
            Source::Channel => self.row_of(&id),
            Source::Thread => self.thread_message(&id).map(|_| 0),
        };
        if row.is_none() || !self.entries.picker.is_open() {
            self.close_reaction_picker(false);
            return false;
        }
        let i = row.unwrap();
        let inside = |p: Option<(i32, i32)>| p.is_some_and(|(x, y)| rect.contains(x, y));
        match e {
            Event::Key(Key::Escape) => {
                self.close_reaction_picker(true);
                return true;
            }
            Event::Blur => {
                self.close_reaction_picker(false);
                return false;
            }
            Event::Move(x, y) => {
                self.pointer = Some((*x, *y));
                // The thread under the panel keeps its own pointer, which
                // a press beside the panel still lands on.
                self.panel.point(*x, *y);
            }
            Event::Down | Event::Secondary if !inside(self.pointer) => {
                let trigger = self.pointer.is_some_and(|(x, y)| match source {
                    Source::Channel => self.entry_hit(x, y) == Some(Control::Pick(i)),
                    Source::Thread => self.thread_pick_at(x, y, &id),
                });
                if !trigger {
                    self.close_reaction_picker(false);
                }
                return false;
            }
            Event::Up if !inside(self.pointer) => return false,
            _ => {}
        }
        if let Some(value) = self.entries.picker.event(e, area) {
            // One reaction is one emoji: the panel closes behind it.
            self.close_reaction_picker(false);
            match source {
                Source::Channel => self.toggle_reaction(i, &value),
                Source::Thread => self.toggle_thread_reaction(&id, &value),
            }
        }
        if let Some(source) = self.entries.picker.take_preview() {
            self.emoji_gallery(source);
        }
        if !self.entries.picker.is_open() {
            self.entries.picking = None;
        }
        true
    }
    pub(super) fn paint_reaction_picker(&self, s: &mut Surface) {
        if let Some(area) = self.reaction_picker_area() {
            self.entries.picker.draw(s, area, &self.images.emoji);
        }
    }
}
