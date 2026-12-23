//! The providers' players in the cards of video links, as the web's
//! `VideoEmbedAttachment` and `ProviderPlayerFrame`. A press on play puts the
//! player where the picture was, in the message, and nothing is asked of the
//! provider before it. Each is a page in an engine helper of its own
//! (`PageBody::player`), so one that fails takes nothing else with it, and
//! several may play together, as on the web.
//!
//! A player lives while its message and link are in the open channel or in
//! the open thread, scrolled into view or not; behind a call's view it plays
//! on. When the message, the channel or the thread goes, the player ends with
//! its process. The message store keeps the rows with a player
//! (`stellarr_client::Playing`), which it would drop from a long channel.
//!
//! The card is one stop of the keyboard. A press on it, or Enter, gives the
//! page the keys, and Escape takes them back. The wheel stays with the
//! messages.
use super::activities::{Ask, Body, Dock, Failure, PageBody, Tab};
use super::*;
use crate::channel_panel::Keys;
use std::sync::mpsc::Receiver;
use std::time::Duration;
use stellarr_client::Playing;

#[cfg(test)]
mod tests;

/// The most cards of one message that remember a player (`Row::playing`).
const CARDS: usize = u64::BITS as usize;
/// The corners of a card inside its hairline.
const CORNER: u32 = 9;
/// The ring that turns until the player has loaded.
const WAITS: u32 = 28;

/// A video as its card knows it, for a press on play.
pub(crate) struct Film {
    pub(crate) message: String,
    /// Which of the message's cards it is.
    pub(crate) card: usize,
    /// The address of its player, where the app has one.
    pub(crate) player: Option<String>,
    pub(crate) title: String,
    /// The link, for the browser.
    pub(crate) url: String,
}

/// The card a player is in.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Place {
    /// In the open thread, not in the channel.
    thread: bool,
    message: String,
    card: usize,
}

struct Player {
    place: Place,
    src: String,
    url: String,
    body: PageBody,
    /// The box and the display's scale the page was last given.
    size: Option<(u32, u32, f32)>,
    /// Whether the page was last told that it shows.
    shown: Option<bool>,
    /// Where it is on screen, while any of it is.
    stage: Option<Rect>,
    /// Where on it the page last heard the pointer.
    over: Option<(i32, i32)>,
}

impl Player {
    fn new(place: Place, src: String, url: String, body: PageBody) -> Self {
        Self {
            place,
            src,
            url,
            body,
            size: None,
            shown: None,
            stage: None,
            over: None,
        }
    }
    fn feed(&mut self, event: &Event, pointer: Option<(i32, i32)>) -> bool {
        let area = self.stage.unwrap_or_default();
        self.body.feed(area, event, pointer)
    }
}

#[derive(Default)]
pub(crate) struct Players {
    list: Vec<Player>,
    /// The one that fills the window.
    full: Option<Place>,
    /// A press or a key gave a page the keyboard since the last look.
    taken: bool,
    /// The rows the message store keeps, and what it was last told.
    rows: Playing,
    told: Vec<String>,
}

impl Players {
    fn at(&self, place: &Place) -> Option<&Player> {
        self.list.iter().find(|p| p.place == *place)
    }
    fn at_mut(&mut self, place: &Place) -> Option<&mut Player> {
        self.list.iter_mut().find(|p| p.place == *place)
    }
    fn full(&self) -> Option<&Player> {
        self.at(self.full.as_ref()?)
    }
    /// The one whose page has the keyboard.
    fn keyed(&self) -> Option<&Player> {
        self.list.iter().find(|p| p.body.focused())
    }
    fn blur(&mut self) {
        for p in self.list.iter_mut().filter(|p| p.body.focused()) {
            p.body.blur()
        }
    }
    /// The channel's messages with a player.
    fn messages(&self) -> Vec<String> {
        let own = self.list.iter().filter(|p| !p.place.thread);
        own.map(|p| p.place.message.clone()).collect()
    }
}

impl Row {
    /// Whether the video of its `n`th card plays in it.
    pub(crate) fn plays(&self, n: usize) -> bool {
        n < CARDS && self.playing & (1 << n) != 0
    }
    /// Notes whether it does. True when that changed.
    fn set_playing(&mut self, n: usize, plays: bool) -> bool {
        let changed = n < CARDS && self.plays(n) != plays;
        if changed {
            self.playing ^= 1 << n
        }
        changed
    }
}

impl ChatScene {
    /// Plays a video in its card. Gives it back where no player can, as
    /// without the engine, and the browser takes it then.
    pub(crate) fn play_film(&mut self, film: Film, thread: bool) -> Result<(), Film> {
        let src = film.player.clone().filter(|_| film.card < CARDS);
        let Some(src) = src else {
            return Err(film);
        };
        let Some(body) = self.player_page(&src, &film.title) else {
            return Err(film);
        };
        let place = Place {
            thread,
            message: film.message,
            card: film.card,
        };
        self.players.list.retain(|p| p.place != place);
        self.players
            .list
            .push(Player::new(place, src, film.url, body));
        self.settle_players();
        Ok(())
    }
    /// Gives the page in a card the keyboard, as Enter on the card does.
    pub(crate) fn enter_player(&mut self, thread: bool, message: &str, card: usize) {
        let place = Place {
            thread,
            message: message.to_owned(),
            card,
        };
        if let Some(p) = self.players.at_mut(&place) {
            p.body.take_keys();
            self.players.taken = true;
        }
    }
    /// The rows the message store keeps for the players from now on.
    pub fn player_rows(&mut self, rows: Playing) {
        rows.set(self.players.messages());
        self.players.rows = rows;
    }

    /// The message of a player, while it is open.
    fn player_row(&self, place: &Place) -> Option<&Row> {
        if self.social.open {
            None
        } else if place.thread {
            self.thread_message(&place.message)
                .filter(|_| self.panel.open)
        } else {
            let mut rows = self.room().messages.iter();
            rows.find(|row| row.has_id(&place.message))
        }
    }
    /// The stop of a player in the open channel or thread and where it is,
    /// with the part of the window its messages are in.
    fn player_stop(&self, place: &Place) -> Option<(Control, Rect, Rect)> {
        let front = if place.thread {
            self.thread_front()?
        } else {
            self.channel_front()
        };
        let mut rows = front.messages.iter();
        let i = rows.position(|row| row.has_id(&place.message))?;
        let (k, r) = self.player_target(&front, i, place.card)?;
        Some((Control::Preview(i, k), r, front.view))
    }
    /// The player under the pointer, its stop and the pointer.
    fn player_under(&self) -> Option<(Place, Control, (i32, i32))> {
        let (thread, at) = match (self.pointer, self.panel.pointed()) {
            (Some(at), _) => (false, at),
            (None, at) => (true, at?),
        };
        if self.own_over(at) {
            return None;
        }
        let (front, i, k) = if thread {
            let (i, k) = self.thread_card_under(at)?;
            (self.thread_front()?, i, k)
        } else {
            let Control::Preview(i, k) = self.hit()? else {
                return None;
            };
            (self.channel_front(), i, k)
        };
        let place = Place {
            thread,
            message: front.messages.get(i)?.wire()?.id.clone(),
            card: self.player_card(&front, i, k)?,
        };
        Some((place, Control::Preview(i, k), at))
    }

    /// Something of the app's took the messages' place.
    fn players_hidden(&self) -> bool {
        self.social.open
            || self.room_in_call()
            || self.stage_fullscreen()
            || self.appearance.open
            || self.gallery_open()
            || self.clip_viewer_open()
            || self.activity_hides_room()
    }
    /// The messages have neither the pointer nor the keys: something of the
    /// app's lies over them, or they are not there.
    fn players_covered(&self) -> bool {
        self.players_hidden()
            || self.keys_over_field()
            || self.activity_layer() == ActivityLayer::Alone
            || self.shell.menu.is_some()
            || self.shell.share_warning
            || self.shell.drawer
            || self.overlay()
    }

    /// Follows the players after a frame's worth of time or an event: ends
    /// those whose message or link went, and tells the others where they are.
    /// True when anything shown changed.
    pub(crate) fn settle_players(&mut self) -> bool {
        // The stage's own window has a geometry of its own, and no messages.
        let none = self.players.list.is_empty() && self.players.told.is_empty();
        if none || self.in_popout() {
            return false;
        }
        let ended = self.end_players();
        let marked = self.mark_channel_players();
        let thread = self.mark_thread_players();
        if thread {
            self.reflow_thread();
        }
        self.place_players();
        self.point_players();
        let messages = self.players.messages();
        if self.players.told != messages {
            self.players.rows.set(messages.clone());
            self.players.told = messages;
        }
        ended || marked || thread
    }
    /// Ends the players whose card is gone. One whose card shows another
    /// video now plays that, as the web's frame does. True when any did.
    fn end_players(&mut self) -> bool {
        let mut list = std::mem::take(&mut self.players.list);
        let (mut ended, mut anew) = (vec![], false);
        list.retain_mut(|p| {
            let row = self.player_row(&p.place);
            let card = row.and_then(|row| row.cards().get(p.place.card));
            let next = card.and_then(|card| Some((card, card.player()?)));
            if next.is_some_and(|(_, src)| src == p.src) {
                return true;
            }
            let other = next.and_then(|(card, src)| {
                let body = self.player_page(src, card.film_title())?;
                Some((src.to_owned(), card.url.clone(), body))
            });
            let Some((src, url, body)) = other else {
                ended.push(p.place.clone());
                return false;
            };
            *p = Player::new(p.place.clone(), src, url, body);
            anew = true;
            true
        });
        self.players.list = list;
        for place in &ended {
            self.unmark_player(place);
        }
        if self.players.full().is_none() {
            self.players.full = None;
        }
        anew || !ended.is_empty()
    }
    /// The card of a player that ended has its picture again.
    fn unmark_player(&mut self, place: &Place) {
        if place.thread {
            let row = self.panel.thread_row_mut(self.active, &place.message);
            if row.is_some_and(|row| row.set_playing(place.card, false)) {
                self.reflow_thread();
            }
            return;
        }
        let (column, style) = (self.geometry.column(), self.appearance.style);
        for room in &mut self.rooms {
            let mut rows = room.messages.iter();
            let Some(i) = rows.position(|row| row.has_id(&place.message)) else {
                continue;
            };
            let row = &mut room.messages[i];
            if row.set_playing(place.card, false) {
                room.timeline.set_height(i, row.height(column, style));
            }
        }
    }
    /// Gives the channel's cards with a player its box. True when one had
    /// another.
    fn mark_channel_players(&mut self) -> bool {
        let (column, style) = (self.geometry.column(), self.appearance.style);
        let room = &mut self.rooms[self.active];
        let mut changed = false;
        for Player { place, .. } in self.players.list.iter().filter(|p| !p.place.thread) {
            let mut rows = room.messages.iter();
            let Some(i) = rows.position(|row| row.has_id(&place.message)) else {
                continue;
            };
            let row = &mut room.messages[i];
            if row.set_playing(place.card, true) {
                room.timeline.set_height(i, row.height(column, style));
                changed = true;
            }
        }
        changed
    }
    /// The same for the open thread, which is to be measured again when it
    /// gives true.
    pub(crate) fn mark_thread_players(&mut self) -> bool {
        let mut changed = false;
        for Player { place, .. } in self.players.list.iter().filter(|p| p.place.thread) {
            let row = self.panel.thread_row_mut(self.active, &place.message);
            changed |= row.is_some_and(|row| row.set_playing(place.card, true));
        }
        changed
    }
    pub(crate) fn player_runs(&self) -> bool {
        !self.players.list.is_empty()
    }
    /// Tells the players' pages whether the main window shows.
    pub(crate) fn players_seen(&mut self, seen: bool) {
        for p in &mut self.players.list {
            p.body.seen(seen)
        }
    }
    /// Tells every page its box and whether it shows, and takes the keyboard
    /// from one whose card lost it.
    fn place_players(&mut self) {
        let (hidden, covered) = (self.players_hidden(), self.players_covered());
        let (scale, full) = (self.page_scale(), self.players.full.clone());
        let window = Rect::new(0, 0, self.geometry.w, self.geometry.h);
        let mut list = std::mem::take(&mut self.players.list);
        for p in &mut list {
            let whole = full.as_ref() == Some(&p.place);
            let stop = self.player_stop(&p.place);
            // A thread spread over the room lies on the channel's messages.
            let under = !p.place.thread && self.room_covered();
            p.stage = if whole {
                Some(window)
            } else {
                let away = hidden || under || full.is_some();
                let seen = |(_, r, view): &(Control, Rect, Rect)| r.intersection(*view).is_some();
                stop.filter(|stop| !away && seen(stop)).map(|(_, r, _)| r)
            };
            p.body.dock(Dock {
                full: whole,
                ..Dock::default()
            });
            if let Some(r) = p.stage {
                // By its size alone: a scroll moves the box and leaves the
                // page's picture as it is.
                let size = (r.width, r.height, scale);
                if p.size.replace(size) != Some(size) {
                    p.body.resize(Rect::new(0, 0, r.width, r.height), scale)
                }
            }
            let shown = p.stage.is_some();
            if p.shown.replace(shown) != Some(shown) {
                p.body.shown(shown)
            }
            let keyed = stop.is_some_and(|(c, ..)| {
                if p.place.thread {
                    self.panel.open && self.thread_keyed() == Some(c)
                } else {
                    self.focus.focused == Some(c)
                }
            });
            if p.body.focused() && !whole && (covered || !keyed) {
                p.body.blur()
            }
        }
        self.players.list = list;
    }
    /// Tells the pages where on them the pointer is, or that it left.
    fn point_players(&mut self) {
        let free = self.players.full.is_none() && !self.players_covered();
        let under = free.then(|| self.player_under()).flatten();
        for p in &mut self.players.list {
            if p.body.held() || self.players.full.as_ref() == Some(&p.place) {
                continue;
            }
            let here = under.as_ref().filter(|(place, ..)| *place == p.place);
            let at = here.map(|(.., at)| *at);
            let over = at.zip(p.stage).map(|((x, y), r)| (x - r.x, y - r.y));
            if over == p.over {
                continue;
            }
            p.over = over;
            match at {
                Some((x, y)) => p.feed(&Event::Move(x, y), at),
                None => p.feed(&Event::Leave, None),
            };
        }
    }
    /// The end of an event. `pressed` when it was a press, which takes the
    /// keyboard from a page it did not land on.
    pub(crate) fn follow_players(&mut self, pressed: bool) -> bool {
        if self.players.list.is_empty() || self.in_popout() {
            return false;
        }
        if !std::mem::take(&mut self.players.taken) && pressed {
            self.players.blur()
        }
        self.settle_players()
    }

    /// What the players in the messages take of the input: a press on one, a
    /// press it holds wherever the pointer goes, and the keys of the one that
    /// has the keyboard. The wheel goes on to the messages.
    pub(crate) fn player_event(&mut self, event: &Event) -> bool {
        if let Some(n) = self.players.list.iter().position(|p| p.body.held()) {
            match event {
                Event::Move(x, y) => {
                    match &mut self.pointer {
                        Some(at) => *at = (*x, *y),
                        None => self.panel.point(*x, *y),
                    }
                    return self.players.list[n].feed(event, Some((*x, *y)));
                }
                Event::Up => {
                    let at = self.pointer.or(self.panel.pointed());
                    return self.players.list[n].feed(event, at);
                }
                // The window lost the pointer or the focus with the button
                // down: the page hears it come up.
                Event::Leave | Event::Blur => {
                    self.players.list[n].feed(&Event::Up, None);
                    return false;
                }
                _ => {}
            }
        }
        match event {
            Event::Down | Event::Secondary => {
                if self.players.list.is_empty() || self.players_covered() {
                    return false;
                }
                let Some((place, stop, at)) = self.player_under() else {
                    return false;
                };
                if place.thread {
                    self.focus_thread_entry(stop);
                } else {
                    self.focus = Focus::default();
                    self.focus.focused = Some(stop);
                    self.focus.hovered = Some(stop);
                    self.panel.keys(Keys::Elsewhere);
                }
                self.preedit.clear();
                self.players.taken = true;
                let p = self.players.at_mut(&place);
                p.is_some_and(|p| p.feed(event, Some(at)))
            }
            Event::Key(_)
            | Event::Extend(_)
            | Event::Raw(_)
            | Event::Text(_)
            | Event::Paste(_)
            | Event::Preedit(_)
            | Event::Tab { .. }
                if !self.players_covered() =>
            {
                self.player_key(event)
            }
            _ => false,
        }
    }
    fn player_key(&mut self, event: &Event) -> bool {
        let mut list = self.players.list.iter_mut();
        let Some(p) = list.find(|p| p.body.focused()) else {
            return false;
        };
        match event {
            Event::Key(Key::Escape) => {
                p.body.blur();
                true
            }
            Event::Tab { reverse } => {
                let area = p.stage.unwrap_or_default();
                let took = p.body.tab(area, *reverse) == Tab::Took;
                if !took {
                    p.body.blur()
                }
                took
            }
            _ => p.feed(event, None),
        }
    }
    /// The page of a player has the keyboard, so its card shows no ring.
    pub(crate) fn player_keyed(&self) -> bool {
        self.players.keyed().is_some()
    }
    /// It takes keys as they are, going down and coming up.
    pub(crate) fn player_raw_keys(&self) -> bool {
        let keyed = self.players.keyed();
        keyed.is_some_and(|p| p.body.raw_keys())
            && (self.players.full.is_some() || !self.players_covered())
    }
    /// The page's own cursor, over one.
    pub(crate) fn player_cursor(&self) -> Option<Cursor> {
        if self.players.list.is_empty() {
            return None;
        }
        if let Some(p) = self.players.full() {
            return Some(p.body.cursor(p.stage?, self.pointer?));
        }
        let (place, _, at) = (!self.players_covered()).then(|| self.player_under())??;
        let p = self.players.at(&place)?;
        Some(p.body.cursor(p.stage?, at))
    }

    /// A player fills the window.
    pub(crate) fn player_full(&self) -> bool {
        self.players.full.is_some()
    }
    /// Gives the window back to the messages. True when a player had it.
    pub(crate) fn leave_full_player(&mut self) -> bool {
        let had = self.players.full.take().is_some();
        if had {
            self.settle_players();
        }
        had
    }
    /// Every input while a player fills the window: all of it is the page's
    /// but Escape, which leaves.
    pub(crate) fn full_player_event(&mut self, event: &Event) -> bool {
        let Some(place) = self.players.full.clone() else {
            return false;
        };
        match event {
            Event::Key(Key::Escape) => return self.leave_full_player(),
            Event::Move(x, y) => self.pointer = Some((*x, *y)),
            Event::Leave | Event::Blur => self.pointer = None,
            Event::Down | Event::Secondary => self.players.taken = true,
            _ => {}
        }
        let at = self.pointer;
        if let Some(p) = self.players.at_mut(&place) {
            match event {
                Event::Tab { reverse } => {
                    p.body.tab(p.stage.unwrap_or_default(), *reverse);
                }
                Event::Blur if p.body.held() => {
                    p.feed(&Event::Up, None);
                }
                _ => {
                    p.feed(event, at);
                }
            }
        }
        true
    }

    /// Takes in what the pages raised since the last call. True when the
    /// screen changed.
    pub(crate) fn receive_players(&mut self, now: u64) -> bool {
        if self.players.list.is_empty() {
            return false;
        }
        let mut asked = vec![];
        for p in &mut self.players.list {
            let asks = p.body.asks().into_iter();
            asked.extend(asks.map(|ask| (p.place.clone(), ask)));
        }
        let mut redraw = false;
        for (place, ask) in asked {
            redraw |= self.grant_player(&place, ask, now)
        }
        let failed = |p: &Player| Some((p.place.clone(), p.body.failure()?));
        let lost: Vec<_> = self.players.list.iter().filter_map(failed).collect();
        for (place, failure) in lost {
            self.lose_player(&place, failure);
            redraw = true;
        }
        self.settle_players() || redraw
    }
    fn grant_player(&mut self, place: &Place, ask: Ask, now: u64) -> bool {
        let full = self.players.full.as_ref() == Some(place);
        match ask {
            Ask::Redraw => {
                let p = self.players.at(place);
                p.is_some_and(|p| p.stage.is_some())
            }
            // Past its last stop the page starts over in full screen, where
            // there is nothing else.
            Ask::Left { next } if full => {
                if let Some(p) = self.players.at_mut(place) {
                    p.body.tab(p.stage.unwrap_or_default(), !next);
                }
                false
            }
            // Its card still has the app's focus, and Tab goes on from there.
            Ask::Left { next } => self.event(Event::Tab { reverse: !next }, now),
            Ask::Full(true) => {
                let free = self.players.full.is_none() && !self.players_covered();
                if free {
                    self.players.full = Some(place.clone());
                    self.focus.pressed = None;
                }
                free
            }
            Ask::Full(false) => full && self.leave_full_player(),
            // One request goes to the app's loop at a time; one more is let go.
            Ask::Copy(text) => self.act_for_player(Action::Copy(text)),
            Ask::Open(url) => self.act_for_player(Action::OpenWeb(url)),
            Ask::Peek | Ask::Notice(_) => false,
        }
    }
    fn act_for_player(&mut self, action: Action) -> bool {
        let free = self.action.is_none();
        if free {
            self.action = Some(action);
        }
        free
    }
    /// A player that cannot go on gives its card the picture back. Where the
    /// engine did not start at all the browser takes the video, as without
    /// an engine.
    fn lose_player(&mut self, place: &Place, failure: Failure) {
        let mut list = self.players.list.iter();
        let Some(n) = list.position(|p| p.place == *place) else {
            return;
        };
        let p = self.players.list.remove(n);
        self.unmark_player(place);
        if self.players.full.as_ref() == Some(place) {
            self.players.full = None;
        }
        if failure == Failure::Start && self.act_for_player(Action::OpenWeb(p.url)) {
            return;
        }
        self.notice(web!("attachment.playbackError"));
    }
    /// Stops every player, which has `patience` to close, for the app's exit.
    /// What it gives back hears once each is gone.
    pub(crate) fn stop_players(&mut self, patience: Duration) -> Vec<Receiver<()>> {
        let players = self.players.list.iter_mut();
        players.filter_map(|p| p.body.stop(patience)).collect()
    }

    /// Draws the player of a card on its `stage`: the card's own `poster`
    /// with a ring that turns until the page has loaded, then the page.
    pub(crate) fn paint_player(
        &self,
        s: &mut Surface,
        stage: Rect,
        (thread, message, card): (bool, &str, usize),
        poster: impl Fn(&mut Surface),
    ) {
        let here = |p: &&Player| {
            p.place.thread == thread && p.place.message == message && p.place.card == card
        };
        let page = self.players.list.iter().find(here);
        let page = page.filter(|p| p.body.ready());
        let drawn = page.and_then(|p| {
            p.body
                .with_picture(|w, h, rgba| paint_page(s, stage, w, h, rgba))
        });
        if drawn == Some(true) {
            return;
        }
        poster(s);
        // A picture past what one frame draws leaves the poster alone.
        if drawn.is_none() {
            let x = stage.x + (stage.width as i32 - WAITS as i32) / 2;
            let y = stage.y + (stage.height as i32 - WAITS as i32) / 2;
            controls::spinner(s, Rect::new(x, y, WAITS, WAITS), embeds::ON_VEIL);
        }
    }
    /// The player over the whole window, while there is one.
    pub(crate) fn paint_full_player(&self, s: &mut Surface) -> bool {
        let Some(p) = self.players.full() else {
            return false;
        };
        s.clear(self.appearance.tones.surface_stage);
        p.body
            .paint(s, p.stage.unwrap_or_default(), self.pointer, true);
        true
    }
}

/// Draws a page's picture on `stage`, inside the card's upper corners. False
/// when the frame has no room left for it.
fn paint_page(s: &mut Surface, stage: Rect, w: u32, h: u32, rgba: &[u8]) -> bool {
    let near = CORNER.min(stage.height);
    let edge = Rect::new(stage.x, stage.y, stage.width, near);
    let rest = Rect::new(
        stage.x,
        stage.y + near as i32,
        stage.width,
        stage.height - near,
    );
    let at = s.device(stage);
    if w.abs_diff(at.width) > 1 || h.abs_diff(at.height) > 1 {
        // Made for another box, until the page has painted for this one.
        return s.with_clip(edge, |s| s.cover(stage, w, h, rgba, CORNER))
            && s.with_clip(rest, |s| s.cover(stage, w, h, rgba, 0));
    }
    // Only as many of its rows as the corners take are drawn twice.
    let top = Rect::new(
        stage.x,
        stage.y,
        stage.width,
        (2 * CORNER).min(stage.height),
    );
    let rows = s.device(top).height.min(h);
    let strip = &rgba[..4 * w as usize * rows as usize];
    s.with_clip(edge, |s| s.cover(top, w, rows, strip, CORNER))
        && s.with_clip(rest, |s| s.bitmap_at_pixels(stage, w, h, rgba))
}

mod access {
    //! The player over the whole window, as assistive technology reads it.
    use super::*;
    use crate::accessibility::{Snapshot, Target};
    use accesskit::{Node, Role};

    impl ChatScene {
        /// A dialog named for the video with the page in it, which has the
        /// keyboard. False while no player fills the window.
        pub(crate) fn accessible_full_player(&self, tree: &mut Snapshot) -> bool {
            let Some(p) = self.players.full() else {
                return false;
            };
            let r = p.stage.unwrap_or_default();
            let row = self.player_row(&p.place);
            let card = row.and_then(|row| row.cards().get(p.place.card));
            let title = card.map_or("", |card| card.film_title());
            let mut dialog = Node::new(Role::Dialog);
            dialog.set_label(title);
            dialog.set_modal();
            tree.plain(Target::Read, r, dialog);
            let outer = tree.enter();
            let keyed = p.body.focused();
            tree.control(Target::Viewer(0), r, Role::Button, title, keyed);
            tree.leave(outer);
            true
        }
        /// A reader's focus on that page gives it the keyboard.
        pub(crate) fn focus_full_player(&mut self) -> bool {
            let Some(place) = self.players.full.clone() else {
                return false;
            };
            let p = self.players.at_mut(&place);
            p.is_some_and(|p| p.body.focus_stop(0))
        }
    }
}
