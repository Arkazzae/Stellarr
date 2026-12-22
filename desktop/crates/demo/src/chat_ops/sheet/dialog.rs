//! The dialogs around servers: creating one, finding or joining one, inviting
//! people, and adding a channel or a category. They share the sheet's state
//! and requests, but the web sets them apart from the settings sheet with
//! their own cards, and so are laid out, drawn and driven here.
use super::*;
use crate::accessibility::Snapshot;
use crate::chat_ops::card::{
    BIG, Card, Entry, Mark, Now, Pen, Piece, Row, Said, Stir, Stop, end, foot, type_in,
};
use crate::controls::{Look, Place, Well};
use crate::dialog::{CREATE, Entrance, SHORT, show};
use crate::settings_frame::Dragged;
use crate::shell::ellipsize_face;
use accesskit::{Live, Role};
use stellarr_ui::text::Face;
mod create;
mod discover;
mod invite;
mod place;
#[cfg(test)]
mod tests;

/// A dialog's place in the window, before its height is known.
struct Fit {
    /// Under 768 px it fills the window, with no edge of its own.
    full: bool,
    window: Rect,
    wide: u32,
    /// What it leaves of the window's width and height.
    spare: u32,
}
impl Fit {
    /// `.act-modal .am-card`, `most` wide.
    fn of(chat: &ChatScene, most: u32) -> Self {
        Self::within(chat, most, 64)
    }
    fn within(chat: &ChatScene, most: u32, spare: u32) -> Self {
        let window = Rect::new(0, 0, chat.geometry.w, chat.geometry.h);
        let full = window.width < 768;
        let wide = if full {
            window.width
        } else {
            most.min(window.width - spare)
        };
        Self {
            full,
            window,
            wide,
            spare,
        }
    }
    /// The tallest it may be.
    fn most(&self) -> u32 {
        if self.full {
            self.window.height
        } else {
            self.window.height.saturating_sub(self.spare)
        }
    }
    /// The card, `tall` high, in the middle of the window.
    fn card(&self, tall: u32) -> Rect {
        let tall = if self.full {
            self.window.height
        } else {
            tall.min(self.most())
        };
        let over = |a: u32, b: u32| (a.saturating_sub(b) as i32 + 1) / 2;
        Rect::new(
            over(self.window.width, self.wide),
            self.window.y + over(self.window.height, tall),
            self.wide,
            tall,
        )
    }
    /// The width of the card's own edge.
    fn edge(&self) -> i32 {
        i32::from(!self.full)
    }
    fn finish(&self, at: Rect, pen: Pen<Hit>, title: &str, detail: &str) -> Card<Hit> {
        Card {
            at,
            full: self.full,
            radius: 16,
            ground: ROOM,
            line: LINE,
            pieces: pen.pieces,
            stops: pen.stops,
            view: Rect::default(),
            wheel: Rect::default(),
            max: 0,
            title: title.into(),
            detail: detail.into(),
        }
    }
}

/// `.dlg-who`: a name over a quieter line, each cut to end by `end`, in the
/// middle of `row`.
fn who(p: &mut Pen<Hit>, x: i32, row: Rect, end: i32, name: &str, detail: &str) {
    let room = (end - x).max(0) as u32;
    // Lines of 18.2 and 15.6 px.
    let mut words = Pen::<Hit>::new(x, row.y, room);
    words.y += (row.height as f32 - 33.8) / 2.;
    for (text, face, line, ink) in [
        (name, Face::new(14, 550), 1820, INK),
        (detail, Face::regular(12), 1560, DIM),
    ] {
        let text = ellipsize_face(text, face, room);
        p.text(x, Row::at(words.y, line), text, face, ink);
        words.y += line as f32 / 100.;
    }
}

/// Where the web's sign-in and invite screens send an instance's owner to
/// open it to friends.
const ACCESS: &str = "https://github.com/Arkazzae/Stellarr#inviting-friends";

/// The dialogs' names, to draw each on its way in and out.
const DIALOGS: [&str; 5] = [CHANNEL, CATEGORY, DISCOVER, INVITE, SERVER];
const CHANNEL: &str = "new channel";
const CATEGORY: &str = "new category";
const DISCOVER: &str = "find servers";
const INVITE: &str = "invite";
const SERVER: &str = "create server";
/// The server's steps are gone at once; the others leave as they came.
fn entrance(name: &str) -> &'static Entrance {
    if name == SERVER { &CREATE } else { &SHORT }
}

impl Scope {
    /// What tells the dialogs apart while one comes and another leaves.
    fn dialog_name(&self) -> &'static str {
        match self {
            Self::NewChannel => CHANNEL,
            Self::NewSection => CATEGORY,
            Self::Discover => DISCOVER,
            Self::Invite => INVITE,
            Self::NewServer => SERVER,
            _ => "",
        }
    }
}

impl ChatScene {
    /// Whether what is open is laid out here; every other scope is the
    /// settings sheet's.
    pub(super) fn dialog_here(&self) -> bool {
        self.sheet.open && self.sheet.scope.dialog()
    }
    pub(super) fn dialog_card(&self) -> Option<Card<Hit>> {
        if !self.dialog_here() {
            return None;
        }
        let mut card = match self.sheet.scope {
            Scope::Discover => self.discover_dialog(),
            Scope::Invite => self.invite_dialog(),
            Scope::NewServer => self.create_dialog(),
            _ => self.place_dialog(),
        };
        if !card.full && self.sheet.scope != Scope::NewServer {
            card.line = self.appearance.tones.line_subtle;
        }
        Some(card)
    }
    /// The head of a short dialog on the card `at`: the cross in its corner,
    /// the title and the sentence under it, centred over a list to pick from.
    /// The pen it returns stands under them.
    fn short_head(
        &self,
        fit: &Fit,
        at: Rect,
        title: &str,
        detail: &str,
        centred: bool,
    ) -> Pen<Hit> {
        let edge = fit.edge();
        let wide = fit.window.width > fit.window.height;
        let (size, inset, top, left, right) = match (fit.full, centred) {
            (true, true) => (44, 8, if wide { 12 } else { 18 }, 56, 56),
            (true, false) => (44, 8, if wide { 12 } else { 18 }, 16, 64),
            (false, true) => (36, 14, 24, 64, 64),
            (false, false) => (36, 14, 24, 24, 64),
        };
        let inner = at.width - 2 * edge as u32;
        let mut p = Pen::new(at.x + edge + left, at.y + edge + top, inner);
        p.w = inner.saturating_sub((left + right) as u32);
        let cross = Rect::new(
            at.x + at.width as i32 - edge - inset - size,
            at.y + edge + inset,
            size as u32,
            size as u32,
        );
        let locked = self.dialog_locked();
        p.stop(
            cross,
            Hit::Close,
            locked,
            Said::button(web!("common.close")),
        );
        p.pieces.push(Piece::Cross(cross, Hit::Close, locked));
        let head = if centred && !fit.full { 24 } else { 20 };
        let small = if fit.full { 13 } else { 14 };
        let (face, words) = (Face::new(head, 700), Face::regular(small));
        if centred {
            p.middle(title, face, head * 125, INK, p.w);
            p.skip(6);
            // `42ch`.
            p.middle(detail, words, small * 145, BODY, words.width("0") * 42);
        } else {
            p.para(title, face, head * 125, INK);
            p.skip(6);
            p.para(detail, words, small * 145, BODY);
        }
        p
    }
    /// `.dlg-search`, for the query.
    fn search_well(&self, p: &mut Pen<Hit>, full: bool, name: &str, hint: &str, off: bool) {
        let high = if full { 44 } else { 38 };
        let at = Rect::new(p.x, p.top(), p.w, high);
        p.pieces
            .push(Piece::Well(at, Hit::Query, Well::Joined, false));
        let icon = Rect::new(at.x + 13, at.y + (high as i32 - 14) / 2, 14, 14);
        p.pieces.push(Piece::Icon(icon, "search", DIM));
        let text = Rect::new(at.x + 35, at.y, at.width.saturating_sub(48), high);
        let face = if full { BIG } else { Face::regular(13) };
        p.stop(text, Hit::Query, off, Said::new(Role::SearchInput, name));
        let entry = Entry::new(Hit::Query, Some(&self.sheet.query), hint, face);
        p.pieces.push(Piece::Entry(text, entry));
        p.skip(high);
    }
    /// `InviteSharingHint` for an address only this machine can open: `lead`
    /// and, wrapped with it as its last words, the way to the guide.
    fn sharing_note(&self, p: &mut Pen<Hit>, lead: &str, face: Face, line: u32, middle: bool) {
        let link = web!("auth.setup.configureAccess");
        let note = format!("{lead} {link}");
        let from = note.len() - link.len();
        let start = note.as_ptr() as usize;
        let hit = Hit::Act(Act::OpenAccess);
        let bold = Face::new(face.size(), 500);
        let high = line / 100;
        for part in face.wrap(&note, p.w) {
            let at = part.as_ptr() as usize - start;
            let cut = from.clamp(at, at + part.len()) - at;
            let (plain, linked) = part.split_at(cut);
            let wide = face.width(plain) + bold.width(linked);
            let mut x = p.x;
            if middle {
                x += (p.w as i32 - wide as i32) / 2;
            }
            let y = p.top();
            let row = Row::at(p.y, line);
            if !plain.is_empty() {
                p.text(x, row, plain, face, DIM);
                x += face.width(plain) as i32;
            }
            if !linked.is_empty() {
                let word = Rect::new(x, y, bold.width(linked), high);
                p.stop(word, hit.clone(), false, Said::new(Role::Link, link));
                p.text(x, row, linked, bold, INK);
                let rule = Rect::new(x, foot(word) - 1, word.width, 1);
                let ink = self.appearance.tones.line_strong;
                p.pieces.push(Piece::Plate(rule, 0, ink, None));
            }
            p.y += line as f32 / 100.;
        }
    }
    /// Places a list in `view`, which it may be longer than, with its
    /// scrollbar. Returns how far it scrolls.
    fn dialog_list(&self, p: &mut Pen<Hit>, view: Rect, place: impl Fn(&mut Pen<Hit>)) -> i32 {
        let first = p.stops.len();
        let max = p.scroll(view, view.y as f32, self.sheet.scroll, place);
        for stop in &mut p.stops[first..] {
            stop.scrolls = true;
        }
        max
    }
    /// Draws the open dialog, over one that is on its way out.
    pub(super) fn draw_sheet_dialog(&self, s: &mut Surface) {
        let open = self.dialog_card();
        let here = open.as_ref().map(|_| self.sheet.scope.dialog_name());
        let scrim = self.appearance.tones.scrim_strong;
        for name in DIALOGS.into_iter().filter(|name| Some(*name) != here) {
            show::<()>(s, name, entrance(name), scrim, None, |_, ()| {});
        }
        if let (Some(name), Some(card)) = (here, open) {
            show(
                s,
                name,
                entrance(name),
                scrim,
                Some((card.at, card)),
                |s, card| {
                    let now = Now {
                        pointer: self.pointer,
                        pressed: self.sheet.pressed.as_ref(),
                        focus: self.sheet.focus.as_ref(),
                    };
                    self.paint_on_card(s, &card, &now)
                },
            );
        }
    }
    pub(super) fn dialog_cursor(&self) -> Cursor {
        let Some(card) = self.dialog_card() else {
            return Cursor::Default;
        };
        match self.pointer.and_then(|(x, y)| card.stop(x, y)) {
            Some(stop) if stop.off => Cursor::Default,
            Some(stop) if card.entry(&stop.hit).is_some() => Cursor::Text,
            Some(_) => Cursor::Pointer,
            None => Cursor::Default,
        }
    }
    /// What a press at the pointer means: a control that can be used, or the
    /// way out beside the card.
    fn dialog_under(&self, card: &Card<Hit>) -> Option<Hit> {
        let (x, y) = self.pointer?;
        if !card.at.contains(x, y) {
            return Some(Hit::Back);
        }
        card.stop(x, y).filter(|t| !t.off).map(|t| t.hit.clone())
    }
    /// Input for the open dialog; false leaves the event to the settings
    /// sheet.
    pub(super) fn sheet_dialog_event(&mut self, e: &Event) -> bool {
        let Some(card) = self.dialog_card() else {
            return false;
        };
        match self.card_bar_event(e, &card) {
            Dragged::No => {}
            Dragged::Used => return true,
            Dragged::To(_, at) => {
                self.sheet.scroll = at;
                return true;
            }
        }
        match e {
            Event::Move(x, y) => {
                self.pointer = Some((*x, *y));
                if let Some(hit) = self.sheet.pressed.clone()
                    && let Some((r, entry)) = card.entry(&hit)
                {
                    let at = entry.at(r, true, *x, *y);
                    if let Some(d) = self.dialog_draft() {
                        d.caret = at.min(d.body.len());
                    }
                }
            }
            Event::Leave | Event::Blur => {
                self.pointer = None;
                self.sheet.pressed = None;
            }
            Event::Down => {
                let hit = self.dialog_under(&card);
                if let Some(hit) = &hit
                    && let Some((r, entry)) = card.entry(hit)
                    && let Some((x, y)) = self.pointer
                {
                    let on = self.sheet.focus.as_ref() == Some(hit);
                    let at = entry.at(r, on, x, y);
                    self.sheet.focus = Some(hit.clone());
                    if let Some(d) = self.dialog_draft() {
                        d.caret = at.min(d.body.len());
                        d.anchor = Some(d.caret);
                    }
                }
                self.sheet.pressed = hit;
            }
            Event::Up => {
                let pressed = self.sheet.pressed.take();
                let hit = self.dialog_under(&card);
                if pressed.is_some() && pressed == hit {
                    match hit {
                        Some(Hit::Back) => self.sheet_close_requested(),
                        Some(hit) => {
                            self.sheet.focus = Some(hit.clone());
                            self.dialog_activate(hit)
                        }
                        None => {}
                    }
                }
            }
            Event::Scroll(d) => {
                if self.pointer.is_none_or(|(x, y)| card.wheel.contains(x, y)) {
                    self.dialog_scroll(&card, *d)
                }
            }
            Event::Tab { reverse } => {
                if let Some(stop) = card.next(self.sheet.focus.as_ref(), *reverse) {
                    self.dialog_reach(&card, &stop.clone())
                }
            }
            Event::Key(Key::Escape) => self.sheet_close_requested(),
            Event::Key(Key::PageUp) => {
                self.dialog_scroll(&card, 80 - i64::from(card.view.height));
            }
            Event::Key(Key::PageDown) => {
                self.dialog_scroll(&card, i64::from(card.view.height) - 80);
            }
            Event::Key(k @ (Key::Enter | Key::Submit)) => match self.sheet.focus.clone() {
                Some(hit) if card.entry(&hit).is_some_and(|(_, e)| e.area.is_some()) => {
                    if *k == Key::Enter {
                        self.dialog_text("\n")
                    }
                }
                Some(Hit::Field(_)) => self.dialog_submit(),
                Some(Hit::Query) | None => {}
                Some(hit) => self.dialog_press(&card, hit),
            },
            Event::Text(t) => match self.sheet.focus.clone() {
                Some(hit) if card.entry(&hit).is_some() => self.dialog_text(t),
                Some(hit) if t == " " => self.dialog_press(&card, hit),
                _ => {}
            },
            Event::Key(Key::SelectAll) => {
                if let Some(d) = self.dialog_draft() {
                    d.anchor = Some(0);
                    d.caret = d.body.len();
                }
            }
            Event::Key(k @ (Key::Copy | Key::Cut)) => self.dialog_take(*k == Key::Cut),
            Event::Key(k) => {
                let from = self.sheet.focus.as_ref();
                match from.and_then(|hit| card.turn(hit, *k)).cloned() {
                    Some(stop) => {
                        self.dialog_reach(&card, &stop);
                        self.dialog_activate(stop.hit)
                    }
                    None => self.dialog_edit(&card, *k, false),
                }
            }
            Event::Extend(k) => self.dialog_edit(&card, *k, true),
            _ => {}
        }
        true
    }
    fn dialog_scroll(&mut self, card: &Card<Hit>, by: i64) {
        let at = i64::from(self.sheet.scroll.min(card.max));
        self.sheet.scroll = (at + by).clamp(0, i64::from(card.max)) as i32;
    }
    /// Focuses a control, from Tab or assistive technology, and scrolls to
    /// show it.
    fn dialog_reach(&mut self, card: &Card<Hit>, stop: &Stop<Hit>) {
        self.sheet.scroll = card.reveal(stop, self.sheet.scroll.min(card.max));
        self.sheet.focus = Some(stop.hit.clone());
        // Tab picks what a field holds, as a browser does.
        if let Some(d) = self.dialog_draft() {
            d.anchor = Some(0);
            d.caret = d.body.len();
        }
    }
    /// Moves the focus to the dialog's k-th control for assistive technology.
    pub(super) fn dialog_focus(&mut self, k: usize) -> bool {
        let Some(card) = self.dialog_card() else {
            return false;
        };
        let Some(stop) = card.stops.get(k) else {
            return false;
        };
        self.sheet.pressed = None;
        self.dialog_reach(&card, stop);
        true
    }
    pub(super) fn accessible_dialog(&self, tree: &mut Snapshot) {
        let Some(card) = self.dialog_card() else {
            return;
        };
        self.read_card(tree, &card, self.sheet.focus.as_ref());
        if !self.sheet.error.is_empty() {
            tree.notice(card.at, &self.sheet.error, Live::Assertive);
        }
    }

    /// The draft of the focused field, unless what it says was sent.
    fn dialog_draft(&mut self) -> Option<&mut Draft> {
        // The invite dialog's address is only there to be copied, and the
        // search waits for a list.
        let query = self.sheet.focus == Some(Hit::Query);
        let fixed = match self.sheet.scope {
            Scope::Invite => !query,
            Scope::Discover if query => self.sheet.listing.is_none(),
            _ => self.dialog_locked(),
        };
        if fixed {
            return None;
        }
        let s = &mut self.sheet;
        match s.focus {
            Some(Hit::Field(i)) if i >= LOOSE => {
                let count = s.loose.len().max(i - LOOSE + 1);
                s.loose.resize_with(count, Draft::default);
                s.loose.get_mut(i - LOOSE)
            }
            Some(Hit::Field(i)) => s.form.fields.get_mut(i),
            Some(Hit::Query) => Some(&mut s.query),
            _ => None,
        }
    }
    /// Whether the dialog waits for what it makes, with its fields as they
    /// were sent.
    pub(super) fn dialog_locked(&self) -> bool {
        match self.sheet.scope {
            Scope::Discover => self.sheet.waiting(Wait::Join),
            Scope::Invite => false,
            Scope::NewServer => self.creating(),
            _ => self.sheet.busy(),
        }
    }
    /// `maxlength` of the focused field, in the UTF-16 units it counts.
    fn dialog_limit(&self) -> usize {
        match (&self.sheet.scope, &self.sheet.focus) {
            (Scope::NewChannel | Scope::NewSection, _) => 60,
            (Scope::NewServer, Some(Hit::Field(making::NAME))) => 80,
            (Scope::NewServer, Some(Hit::Field(making::ABOUT))) => 280,
            (Scope::NewServer, _) => 60,
            (Scope::Discover, Some(Hit::Field(_))) => 512,
            _ => 100,
        }
    }
    fn dialog_text(&mut self, text: &str) {
        let limit = self.dialog_limit();
        let about = self.sheet.focus == Some(Hit::Field(making::ABOUT));
        let lines = about && self.sheet.scope == Scope::NewServer;
        let mut value = text.replace("\r\n", "\n").replace(['\r', '\t'], " ");
        if !lines {
            value = value.replace('\n', " ");
        }
        value.retain(|c| c == '\n' || !c.is_control());
        let Some(d) = self.dialog_draft() else { return };
        if type_in(d, &value, limit) {
            self.dialog_typed();
        }
    }
    /// A new letter takes back the refusal of the words before it.
    fn dialog_typed(&mut self) {
        let field = matches!(self.sheet.focus, Some(Hit::Field(_)));
        if self.sheet.scope.creates() || self.sheet.scope == Scope::Discover && field {
            self.sheet.error.clear();
        }
        if self.sheet.focus == Some(Hit::Field(making::NAME)) {
            self.sheet.making.refused = None;
        }
        match self.sheet.focus.clone() {
            // A field scrolled away comes back with the first letter.
            Some(hit @ Hit::Field(_)) => self.show_stop(&hit),
            // What the search leaves is read from its top.
            _ => self.sheet.scroll = 0,
        }
    }
    /// Scrolls the dialog to one of its controls.
    fn show_stop(&mut self, hit: &Hit) {
        let Some(card) = self.dialog_card() else {
            return;
        };
        if let Some(stop) = card.find(hit) {
            self.sheet.scroll = card.reveal(stop, self.sheet.scroll.min(card.max));
        }
    }
    fn dialog_edit(&mut self, card: &Card<Hit>, key: Key, extend: bool) {
        use Key::{Backspace, Delete, Down, End, Home, Left, Right, Up};
        // In several lines the arrows, Home and End go by them.
        let area = self.sheet.focus.as_ref().and_then(|hit| card.entry(hit));
        if let Some((r, entry)) = area.filter(|(_, e)| e.area.is_some())
            && matches!(key, Up | Down | Home | End)
        {
            let to = entry.along(r.width, key);
            if let Some(d) = self.dialog_draft() {
                d.anchor = extend.then_some(d.anchor.unwrap_or(d.caret));
                d.caret = to;
            }
            return;
        }
        if !matches!(key, Backspace | Delete | End | Home | Left | Right) {
            return;
        }
        if let Some(d) = self.dialog_draft() {
            d.move_key(key, extend);
            if matches!(key, Backspace | Delete) {
                self.dialog_typed();
            }
        }
    }
    fn dialog_take(&mut self, cut: bool) {
        if self.sheet.scope == Scope::Invite && self.sheet.focus == Some(invite::LINK) {
            if let Some((text, _)) = self.invite_shown() {
                self.action = Some(Action::Copy(text));
            }
            return;
        }
        let Some(d) = self.dialog_draft() else { return };
        let picked = d.body[d.selection()].to_owned();
        if picked.is_empty() {
            return;
        }
        if cut {
            d.insert("");
            self.dialog_typed();
        }
        self.action = Some(Action::Copy(picked));
    }

    /// Enter or Space on a control, unless it cannot be used now.
    fn dialog_press(&mut self, card: &Card<Hit>, hit: Hit) {
        if card.find(&hit).is_some_and(|stop| !stop.off) {
            self.dialog_activate(hit)
        }
    }
    /// Enter in a field: what the form's own button does, if it can.
    fn dialog_submit(&mut self) {
        match self.sheet.scope {
            Scope::NewChannel | Scope::NewSection if self.can_place() => self.save_sheet(),
            Scope::Discover => self.sheet_act(Act::JoinInvite),
            Scope::NewServer => self.making_submit(),
            _ => {}
        }
    }
    fn dialog_activate(&mut self, hit: Hit) {
        match hit {
            Hit::Reset if self.sheet.scope == Scope::NewServer => self.making_back(),
            Hit::Close | Hit::Reset => self.sheet_close_requested(),
            Hit::Now => self.create_server(making::By::Now),
            Hit::Save => self.dialog_submit(),
            Hit::Act(Act::OpenAccess) => self.action = Some(Action::OpenWeb(ACCESS.into())),
            Hit::Act(act) => {
                let moves = matches!(act, Act::Move(..) | Act::Kind);
                self.sheet_act(act);
                if moves {
                    self.show_new_row()
                }
            }
            _ => {}
        }
    }
}
