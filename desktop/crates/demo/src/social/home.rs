use super::*;
use stellarr_client::social::User;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::{BASE, FAST, Pose};
use stellarr_ui::text::Face;
mod bars;
mod line;
mod rail;
mod title;
pub(crate) use bars::List;
pub(super) use line::SideLine;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum Tab {
    #[default]
    Online,
    All,
    Pending,
    Blocked,
    Add,
}
#[derive(Default)]
pub(super) struct Home {
    pub tab: Tab,
    pub drawer: bool,
    pub profile: Option<String>,
    /// The rail's search has the keyboard.
    pub find: bool,
    /// The Friends page's own field has it: the search or the add form.
    pub typing: bool,
    pub focus: Option<Button>,
    pub(super) query: Draft,
    /// Opened before anything was known of the lists: nothing says yet that
    /// they are empty.
    pub waiting: bool,
    /// How far the Friends page and the column beside it are scrolled.
    pub page: i32,
    pub nearby: i32,
    /// Where the pointer left the header's tabs; None keeps the shown one in
    /// view.
    pub strip: Option<i32>,
    pub(super) recent: Draft,
    rail_scroll: i32,
    /// The pointer, while it is over the window.
    pub mouse: Option<(i32, i32)>,
    /// The scroll bar's thumb it holds, and how far below its top.
    held: Option<(List, i32)>,
}
impl Home {
    /// The side as it opens: on the tab it was left on.
    pub fn on(tab: Tab) -> Self {
        Self {
            tab,
            ..Self::default()
        }
    }
    /// The Friends page goes: what was typed on it goes with it, the tab
    /// waits for it to come back.
    pub fn leave_page(&mut self) {
        self.query = Draft::default();
        self.typing = false;
        self.page = 0;
        self.nearby = 0;
        self.strip = None;
    }
}
/// What a field of the lists shows besides its text.
pub(super) struct Look<'a> {
    pub hint: &'a str,
    pub edge: Option<Color>,
    /// It has the keyboard.
    pub keys: bool,
}
/// How far a highlight has come in, out of 255, at the web's
/// `transition: … var(--dur-fast)`.
pub(super) fn glow(s: &mut Surface, name: &str, id: impl std::hash::Hash, on: bool) -> u8 {
    let level: f32 = s.ease(name, id, if on { 1. } else { 0. }, FAST);
    (level.clamp(0., 1.) * 255.).round() as u8
}
/// The room a scroll bar takes beside what it scrolls.
pub(super) const BAR: i32 = 8;
type Controls = Vec<(Button, Rect, &'static str)>;
#[derive(Clone, Copy)]
pub(super) enum Kind<'a> {
    Friend(Option<&'a str>),
    Incoming(&'a str),
    Outgoing(&'a str),
    Blocked,
}
pub(super) struct Row<'a> {
    pub user: &'a User,
    pub kind: Kind<'a>,
    pub sent: Option<&'a str>,
}
pub(super) fn online(u: &User) -> bool {
    !crate::face::away(&u.presence)
}
fn contains(u: &User, q: &str) -> bool {
    q.is_empty()
        || u.username.to_lowercase().contains(q)
        || u.display_name.to_lowercase().contains(q)
}
impl Panel {
    pub(crate) fn user(&self, id: &str) -> Option<&User> {
        self.list
            .friends
            .iter()
            .map(|f| &f.user)
            .chain(self.list.conversations.iter().map(|c| &c.peer))
            .chain(self.list.requests.iter().map(|r| &r.user))
            .chain(self.list.blocked.iter())
            .find(|u| u.id == id)
    }
    /// The conversations the rail's search leaves, by the names it shows.
    fn recent(&self) -> Vec<&Conversation> {
        let q = self.home.recent.body.trim().to_lowercase();
        self.list
            .conversations
            .iter()
            .filter(|c| c.peer.display_name.to_lowercase().contains(&q))
            .collect()
    }
    /// Whether somebody is in a private call, as far as the server says.
    pub(super) fn calling(&self, user: &str) -> bool {
        self.calls.iter().any(|(id, people)| {
            people.iter().any(|p| p == user) && self.list.conversations.iter().any(|c| &c.id == id)
        })
    }
    /// Waiting for an answer with nothing else to do meanwhile. The lists
    /// stay live: what is pressed in them is sent on, in its turn.
    pub(super) fn busy(&self) -> bool {
        self.pending && (self.conversation.is_some() || self.security.is_some())
    }
    /// The shown list in the web's order: friends by name, the rest as the
    /// server keeps them.
    pub(super) fn people(&self) -> Vec<Row<'_>> {
        let mut rows = self.matches();
        if matches!(self.home.tab, Tab::All | Tab::Online) {
            rows.sort_by_cached_key(|r| order::by_name(&r.user.display_name))
        }
        rows
    }
    /// Everyone in the shown list the search leaves, in no order yet.
    pub(super) fn matches(&self) -> Vec<Row<'_>> {
        let q = self.home.query.body.trim().to_lowercase();
        let mut rows = Vec::new();
        match self.home.tab {
            Tab::Online | Tab::All => {
                for f in &self.list.friends {
                    if self.home.tab == Tab::All || online(&f.user) {
                        rows.push(Row {
                            user: &f.user,
                            kind: Kind::Friend(f.since.as_deref()),
                            sent: None,
                        })
                    }
                }
            }
            // As on web, the search does not narrow the requests.
            Tab::Pending => {
                for r in &self.list.requests {
                    rows.push(Row {
                        user: &r.user,
                        kind: if r.direction == "incoming" {
                            Kind::Incoming(&r.id)
                        } else {
                            Kind::Outgoing(&r.id)
                        },
                        sent: r.sent_at.as_deref(),
                    });
                }
            }
            Tab::Blocked => {
                for u in &self.list.blocked {
                    rows.push(Row {
                        user: u,
                        kind: Kind::Blocked,
                        sent: None,
                    })
                }
            }
            Tab::Add => {}
        }
        if self.home.tab != Tab::Pending {
            rows.retain(|r| contains(r.user, &q));
        }
        rows
    }
    pub(super) fn badge(&self) -> usize {
        self.list
            .requests
            .iter()
            .filter(|r| r.direction == "incoming")
            .count()
    }
}
impl ChatScene {
    pub(super) fn side_width(&self) -> i32 {
        // The web's rail stops being a drawer at 768 px, on both sides.
        if self.geometry.w >= 768 { SIDE } else { 0 }
    }
    pub(super) fn profile_width(&self) -> i32 {
        if self.column_open() { panel::COLUMN } else { 0 }
    }
    pub(super) fn rail_only(&self) -> bool {
        let p = &self.social;
        self.side_width() == 0 && p.home.drawer
    }
    /// The Friends page is open, not a conversation.
    pub(crate) fn friends_shown(&self) -> bool {
        self.social.open && self.social.conversation.is_none()
    }
    /// The profile as a drawer over the room.
    pub(super) fn floating(&self) -> bool {
        let shown = if self.call_has_room() {
            self.call_side() == Some(beside::Side::Profile)
        } else {
            self.social.home.profile.is_some()
        };
        self.profile_width() == 0 && shown && !self.cinema_here()
    }
    /// The list of servers changed: their tiles beside the conversations
    /// stand elsewhere, or went.
    pub(crate) fn social_servers_moved(&mut self, place: &dyn Fn(usize) -> Option<usize>) {
        let social = &mut self.social;
        for held in [
            &mut social.home.focus,
            &mut social.hover,
            &mut social.pressed,
        ] {
            if let Some(Button::Server(i)) = *held {
                *held = place(i).map(Button::Server)
            }
        }
    }
    /// What a press at the pointer would land on.
    pub(super) fn under_pointer(&self) -> Option<Button> {
        let (x, y) = self.social.home.mouse?;
        self.social_pointed()
            .into_iter()
            .find(|(_, r, _)| r.contains(x, y))
            .map(|(b, ..)| b)
    }
    /// Whether the pointer is over `view`, with nothing lying between, and
    /// not busy with a scroll bar.
    pub(super) fn over(&self, view: Rect) -> bool {
        let p = &self.social;
        let (rail, width) = self.dm_rail_span();
        let in_drawer = view.x + view.width as i32 <= rail + width as i32;
        p.home.mouse.is_some_and(|(x, y)| {
            view.contains(x, y)
                && p.home.held.is_none()
                && p.security.is_none()
                && p.friends.ask.is_none()
                && (!self.rail_only() || in_drawer)
                && (!self.floating() || in_drawer && self.side_width() > 0)
                && self.shell.card.is_none()
                && !self.menu_card().is_some_and(|card| card.contains(x, y))
        })
    }
    /// Whether it rests on `r`, by the part of it in `view`: `:hover`, which
    /// covers a whole row, the gaps between its buttons too.
    pub(super) fn rests_on(&self, r: Rect, view: Rect) -> bool {
        (self.social.home.mouse).is_some_and(|(x, y)| r.contains(x, y)) && self.over(view)
    }
    /// A field's box and text, in the page's outline while it has the
    /// keyboard.
    pub(super) fn side_field(&self, s: &mut Surface, r: Rect, line: &SideLine, look: &Look) {
        s.rounded(r, 6, FIELD);
        if let Some(edge) = look.edge {
            s.border(r, 6, 1, edge)
        }
        if look.keys {
            self.rail_ring(s, r, 6, 2, false)
        }
        self.paint_side_line(s, line, look.hint, look.keys)
    }
    /// `.fr-find` and `.dm-find`: no edge until the pointer is on it, `hot`
    /// out of 255.
    pub(super) fn side_search(
        &self,
        s: &mut Surface,
        r: Rect,
        line: &SideLine,
        hint: &str,
        hot: u8,
        keys: bool,
    ) {
        let look = Look {
            hint,
            edge: (hot > 0).then(|| crate::shell::fade(self.rail_tone(LINE), hot)),
            keys,
        };
        self.side_field(s, r, line, &look);
        let y = r.y + (r.height as i32 - 15) / 2;
        icon(s, "search", r.x + 8, y, 15, DIM);
    }
    pub(super) fn home_controls(&self, out: &mut Controls) -> bool {
        // Neither side of the web's has a back or a refresh button: the
        // rail's Friends row leads back.
        out.clear();
        if self.side_width() > 0 {
            self.rail_controls(out)
        }
        if self.social.current().is_some() {
            self.room_head_controls(out);
            if self.profile_width() > 0 {
                self.panel_controls(out)
            }
            // The conversation beside its call; in a drawer it comes with
            // what lies over the room (`overlay_controls`).
            if self.talk_place() == beside::Place::Column {
                self.chat_controls(out)
            }
            return self.talk_place() != beside::Place::Room;
        }
        self.friends_controls(out, false);
        self.panel_controls(out);
        true
    }
    /// The keyboard's stops among `controls`. The lists give all of theirs,
    /// those out of view too, which the focus then brings into it.
    pub(super) fn stops(&self, controls: &[(Button, Rect, &'static str)]) -> Vec<Button> {
        let p = &self.social;
        let has = |b: &Button| controls.iter().any(|(c, ..)| c == b);
        let mut out = Controls::new();
        if p.security.is_none() && has(&Button::Card) {
            // A row's menu keeps the focus inside.
            self.menu_controls(&mut out)
        } else {
            let rail = has(&Button::Exit);
            let page = has(&Button::Tab(Tab::Add));
            // The answers to an incoming call lie over all of it.
            let call = |b: &Button| matches!(b, Button::Answer | Button::Run(Op::Decline(_)));
            out.extend(controls.iter().filter(|(b, ..)| call(b)).cloned());
            if rail {
                out.extend(self.dm_pop_controls());
                self.rail_list(&mut out, true)
            }
            if page {
                self.friends_controls(&mut out, true);
                self.nearby_controls(&mut out, true)
            } else if !(rail && self.rail_only()) {
                let side = if rail { self.side_width() } else { 0 };
                // The rail's footer is in the list already, the header's bell
                // is not.
                let foot = |b: &Button| matches!(b, Button::Footer(_)) && *b != room::BELL;
                let own = |b: &Button| call(b) || rail && foot(b);
                let rest = controls.iter().filter(|(b, r, _)| r.x >= side && !own(b));
                out.extend(rest.cloned())
            }
        }
        // What only takes a press on a ground is no stop.
        let stop = |b: &Button| match b {
            Button::Scrim | Button::Card => false,
            Button::Row(_, part) => part.stop(),
            Button::Footer(c) => !c.rests(),
            _ => true,
        };
        out.into_iter().map(|(b, ..)| b).filter(stop).collect()
    }
    /// Puts the keyboard on `b`, bringing it into view.
    pub(super) fn focus_on(&mut self, b: Button) {
        let home = &mut self.social.home;
        home.find = b == Button::Find;
        home.typing = b == Button::Input && self.social.conversation.is_none();
        if matches!(b, Button::Tab(_)) {
            home.strip = None
        }
        home.focus = Some(b.clone());
        self.give_field_keys(b == Button::Input);
        self.bring_in(&b);
    }
    /// Scrolls what holds `b` until all of it shows.
    fn bring_in(&mut self, b: &Button) {
        let into = |r: Rect, view: Rect| {
            let (top, foot) = (r.y - view.y, r.y + r.height as i32 - bottom(view));
            // Its outline stands 4 px out of it.
            if top < 4 { top - 4 } else { (foot + 4).max(0) }
        };
        if let Button::Server(i) = b {
            self.shell.server_y += into(self.server_place(*i), self.server_clip());
        } else if self.dm_rail_shown()
            && let Some(r) = self.rail_place(b)
        {
            self.social.home.rail_scroll = self.dm_rail_scroll() + into(r, self.rail_view());
        } else if self.social.conversation.is_some() || self.rail_only() {
            return;
        } else if let Some((r, view)) = self.nearby_place(b).zip(self.nearby_view()) {
            self.social.home.nearby = self.nearby_scroll() + into(r, view);
        } else if let Some(r) = self.page_place(b) {
            self.social.home.page = self.page_scroll() + into(r, self.page_view());
        }
        self.settle();
    }
    /// Keeps every list within its reach, as a browser does when what it
    /// scrolls gets shorter, and the highlight on what is under the pointer.
    pub(super) fn settle(&mut self) {
        let tiles = self.shell.servers.len() as i32 * 56;
        let most = (tiles - self.server_clip().height as i32).max(0);
        self.shell.server_y = self.shell.server_y.clamp(0, most);
        self.social.home.rail_scroll = self.dm_rail_scroll();
        if self.social.conversation.is_none() {
            self.social.home.page = self.page_scroll();
            self.social.home.nearby = self.nearby_scroll();
        }
        // A held thumb lights nothing it passes over.
        self.social.hover = match self.social.home.held {
            Some(_) => None,
            None => self.under_pointer(),
        };
    }
    /// Moves what lies under (`x`, `y`) by `d` pixels. False leaves it to
    /// the open conversation.
    fn side_scroll(&mut self, (x, y): (i32, i32), d: i32) -> bool {
        let drawer = self.rail_only();
        let (rail, width) = self.dm_rail_span();
        if self.dm_rail_shown() && x < rail {
            self.shell.server_y = self.shell.server_y.saturating_add(d);
        } else if self.dm_rail_shown() && x < rail + width as i32 {
            self.social.home.rail_scroll = self.dm_rail_scroll().saturating_add(d);
        } else if self.social.conversation.is_some() && !drawer {
            return false;
        } else if drawer {
            // Over the scrim nothing moves.
        } else if self.page_view().contains(x, y) {
            self.social.home.page = self.page_scroll().saturating_add(d);
        } else if self.nearby_view().is_some_and(|v| v.contains(x, y)) {
            self.social.home.nearby = self.nearby_scroll().saturating_add(d);
        } else if self.strip_view().contains(x, y) {
            // No sideways wheel reaches the scene, so this one moves the tabs.
            let to = self.strip_scroll().saturating_add(d);
            self.social.home.strip = Some(to.clamp(0, self.strip_max()));
        }
        self.settle();
        // A menu follows its button until that has gone from view.
        if self.social.friends.menu.is_some() && self.menu_card().is_none() {
            self.social.friends.menu = None
        }
        true
    }
}
pub(super) fn bottom(r: Rect) -> i32 {
    r.y + r.height as i32
}
impl ChatScene {
    /// Paints a button of the rail or of the servers' column. False leaves it
    /// to the room.
    pub(super) fn nav_button(&self, s: &mut Surface, b: &Button, r: Rect) -> bool {
        self.dm_rail_shown() && self.rail_button(s, b, r)
    }
    /// Under 768 px both columns are one drawer over the room. The rail
    /// comes out from under the servers, so the two travel different ways in
    /// the same time. Ask every frame, open or not: it leaves as it came.
    pub(super) fn draw_rail_drawer(&self, s: &mut Surface) {
        if !self.phone() {
            return;
        }
        let away = if self.rail_only() { 0f32 } else { 1. };
        let away = s.ease("dm.rail.away", (), away, BASE);
        if away >= 1. {
            return;
        }
        let (w, h) = (self.geometry.w, self.geometry.h);
        let scrim = self.appearance.tones.scrim;
        s.fill(
            Rect::new(0, 0, w, h),
            crate::shell::fade(scrim, ((1. - away) * 255.).round() as u8),
        );
        let all = |s: &mut Surface| {
            self.paint_dm_rail(s);
            let mut rail = Controls::new();
            self.rail_controls(&mut rail);
            for (b, r, _) in &rail {
                self.rail_button(s, b, *r);
            }
        };
        if away <= 0. {
            return all(s);
        }
        let (x, width) = self.dm_rail_span();
        let (x, end) = (x as u32, x as u32 + width);
        let rail = Rect::new(x as i32, 0, w.saturating_sub(x), h);
        for (part, by) in [(rail, end), (Rect::new(0, 0, x, h), x)] {
            let pose = Pose::REST.moved(-away * by as f32, 0.);
            s.group(pose, part, |s| s.with_clip(part, all));
        }
    }
    pub(super) fn draw_home(&self, s: &mut Surface) -> bool {
        let p = &self.social;
        let h = self.geometry.h;
        if self.side_width() > 0 {
            self.paint_dm_rail(s);
        }
        self.draw_column(s);
        if p.conversation.is_some() {
            return false;
        }
        self.draw_friends(s);
        if self.side_width() > 0 {
            let mut rail = Controls::new();
            self.rail_controls(&mut rail);
            for (b, r, _) in &rail {
                self.nav_button(s, b, *r);
            }
        }
        if !p.notice.is_empty() {
            let (x, end) = self.room_span();
            label(s, x + 20, h as i32 - 22, end - 10, p.notice, 13, LILAC)
        }
        self.paint_dm_activity(s);
        self.draw_overlays(s);
        true
    }
}
impl ChatScene {
    pub(super) fn home_event(
        &mut self,
        event: Event,
        controls: &[(Button, Rect, &'static str)],
    ) -> Option<Event> {
        if self.side_bar_event(&event) {
            return None;
        }
        let drawer = self.rail_only();
        let floating = self.floating();
        // The profile's drawer leaves the rail beside the room in reach.
        let (rail, width) = self.dm_rail_span();
        let on_rail = self.side_width() > 0
            && (self.pointer.or(self.social.home.mouse))
                .is_some_and(|(x, _)| x >= rail && x < rail + width as i32);
        let keys = self.field_has_keys();
        if matches!(event, Event::Key(Key::Escape))
            && self.call_side().is_some()
            && self.overlay_open()
            && !self.social.busy()
        {
            // The drawer over the call; a column stays, as on web.
            self.close_side();
            self.social.home.focus = None;
            return None;
        }
        let p = &mut self.social;
        let focused = (p.home.focus.as_ref()).is_some_and(|b| controls.iter().any(|c| c.0 == *b));
        match event {
            Event::Move(..) => p.home.focus = None,
            Event::Tab { reverse } => {
                let (ring, at) = self.dm_ring(controls);
                let n = ring.len();
                if n > 0 {
                    let next = if reverse {
                        (at.unwrap_or(0) + n - 1) % n
                    } else {
                        at.map_or(0, |i| (i + 1) % n)
                    };
                    self.dm_tab_to(ring[next].clone());
                }
                return None;
            }
            // In an open step Space presses what has the keyboard and turns
            // the box, in which Enter sends the form, as on the web.
            Event::Key(Key::Enter) if focused && p.home.focus == Some(Button::Saved) => {
                if !p.code_ready() {
                    return None;
                }
                p.home.focus = None
            }
            Event::Text(ref t)
                if p.security.is_some()
                    && t == " "
                    && focused
                    && p.home.focus != Some(Button::Input) =>
            {
                if p.home.focus != Some(Button::Saved) {
                    return Some(Event::Key(Key::Enter));
                }
                p.saved ^= !p.busy();
                return None;
            }
            _ if p.security.is_some() => {}
            Event::Down => {
                if p.friends.menu.is_some() && !self.menu_pressed() {
                    return None;
                }
                // A field takes the keyboard as it is pressed, and loses it
                // to a press on anything else.
                let p = &mut self.social;
                p.home.find = p.hover == Some(Button::Find);
                p.home.typing = p.conversation.is_none() && p.hover == Some(Button::Input);
                if !matches!(p.hover, Some(Button::Input | Button::Submit)) {
                    self.give_field_keys(false)
                }
            }
            Event::Key(Key::Escape) if !p.busy() => {
                if let Some(id) = p.friends.menu.take() {
                    p.home.focus = p.home.focus.take().map(|_| Button::Menu(id));
                    return None;
                }
                p.home.focus = None;
                // A search empties as a browser's does, under whatever else
                // the key closes.
                let cleared = if p.home.find {
                    std::mem::take(&mut p.home.recent)
                } else if p.home.typing && p.home.tab != Tab::Add {
                    std::mem::take(&mut p.home.query)
                } else {
                    Draft::default()
                };
                let over = p.home.profile.take().is_some() || drawer;
                if over {
                    p.home.drawer = false;
                    p.confirm = None;
                    p.notice = "";
                }
                // Nothing on the Friends page leaves this side for a key.
                let done = over || p.home.find || p.conversation.is_none();
                if !cleared.body.is_empty() {
                    self.settle()
                }
                if done {
                    return None;
                }
            }
            Event::Key(key @ (Key::Left | Key::Right | Key::Home | Key::End)) if matches!(p.home.focus, Some(Button::Tab(t)) if t != Tab::Add) =>
            {
                // The tablist: arrows move and select, as `FriendsTabList`.
                const TABS: [Tab; 4] = [Tab::Online, Tab::All, Tab::Pending, Tab::Blocked];
                let from = TABS
                    .iter()
                    .position(|t| Some(&Button::Tab(*t)) == p.home.focus.as_ref());
                let from = from.unwrap_or(0);
                let to = match key {
                    Key::Left => (from + 3) % 4,
                    Key::Right => (from + 1) % 4,
                    Key::Home => 0,
                    _ => 3,
                };
                p.home.tab = TABS[to];
                self.focus_on(Button::Tab(TABS[to]));
                return None;
            }
            Event::Scroll(d) if !floating || on_rail => {
                // The pointer the wheel began over, while it glides on.
                let at = self.pointer.or(p.home.mouse)?;
                let d = d.clamp(-100_000, 100_000) as i32;
                return (!self.side_scroll(at, d)).then_some(event);
            }
            Event::Key(Key::Enter) => {
                let page = p.conversation.is_none();
                if floating && !focused {
                    return None;
                }
                match p.home.focus.clone() {
                    // Beside its call the conversation's field waits for a
                    // press.
                    None if !page && !keys => return None,
                    // Enter in a search does nothing, in the form it sends.
                    None | Some(Button::Input | Button::Find) if page || drawer || p.home.find => {
                        if drawer || !p.home.typing || p.home.tab != Tab::Add {
                            return None;
                        }
                        p.home.focus = None;
                    }
                    // Scrolled away since: it comes back before it is pressed.
                    Some(b) if page && !controls.iter().any(|(c, ..)| *c == b) => {
                        self.bring_in(&b);
                        return None;
                    }
                    _ => {}
                }
            }
            Event::Text(_) | Event::Key(_) | Event::Extend(_) if !p.busy() => {
                if p.friends.menu.is_some() {
                    return None;
                }
                if floating && !p.home.find {
                    let press = focused && matches!(&event, Event::Text(t) if t == " ");
                    return press.then_some(Event::Key(Key::Enter));
                }
                let page = p.conversation.is_none();
                if !p.home.find && !drawer && !page {
                    // The space bar presses a button that has the keyboard,
                    // as in a browser; a link takes Enter alone.
                    let press = matches!(&event, Event::Text(t) if t == " ");
                    if press
                        && let Some(b) = &p.home.focus
                        && *b != Button::Input
                    {
                        use crate::inline::stops::Stop::Link;
                        let link = matches!(b, Button::Row(_, talk::RowPart::Word(Link(_))));
                        return (!link).then_some(Event::Key(Key::Enter));
                    }
                    if !keys {
                        // Ctrl+A is the messages' then, as in a channel.
                        if matches!(event, Event::Key(Key::SelectAll)) && self.talk_reachable() {
                            self.pick_all_of(crate::select::List::Private);
                        }
                        return None;
                    }
                    p.home.focus = None;
                    return Some(event);
                }
                if !p.home.find && (drawer || !p.home.typing) {
                    // A button takes the space bar as it takes Enter.
                    let press =
                        matches!(&event, Event::Text(t) if t == " ") && p.home.focus.is_some();
                    return press.then_some(Event::Key(Key::Enter));
                }
                let adding = !p.home.find && p.home.tab == Tab::Add;
                let f = if p.home.find {
                    &mut p.home.recent
                } else if adding {
                    &mut p.friends.add
                } else {
                    &mut p.home.query
                };
                let before = f.body.clone();
                let mut copied = None;
                match event {
                    Event::Text(t) if f.body.len() + t.len() <= 128 => {
                        f.insert(&t.replace(['\n', '\r'], " "))
                    }
                    Event::Key(key) => copied = f.key_at(Rect::default(), Hand::ONE, key, false),
                    Event::Extend(key) => f.move_key(key, true),
                    _ => {}
                }
                let changed = f.body != before;
                p.home.focus = None;
                self.action = copied.map(Action::Copy).or(self.action.take());
                if changed && adding {
                    p.friends.answer = None
                } else if changed {
                    self.settle()
                }
                return None;
            }
            _ => {}
        }
        Some(event)
    }
    /// Leaves for the server side, the open conversation's draft kept for
    /// it. False while a security step holds the panel.
    pub(crate) fn leave_direct(&mut self) -> bool {
        let p = &mut self.social;
        if p.security.is_some() {
            return false;
        }
        p.park_dm_draft();
        *p = p.kept();
        self.focus.focused = None;
        true
    }
    /// Goes over to the server side, for what shows only there. False while
    /// a security step holds the panel.
    pub(crate) fn show_server_side(&mut self) -> bool {
        !self.social.open || self.leave_direct()
    }
    /// Back to the Friends page at once, as a link of the web's: the lists
    /// are there, and their news follow.
    fn go_friends(&mut self) {
        let p = &mut self.social;
        p.home.drawer = false;
        p.home.profile = None;
        if p.conversation.is_none() {
            return;
        }
        p.leave_conversation();
        self.settle_side();
        let p = &mut self.social;
        if p.friends.asked.contains(&Op::Refresh) {
            return;
        }
        p.friends.asked.push(Op::Refresh);
        p.pending = true;
        self.action = Some(Action::Social(Op::Refresh));
    }
    pub(super) fn navigate(&mut self, b: &Button) -> bool {
        let p = &mut self.social;
        let focus = p.home.focus.take();
        if p.security.is_some() {
            return false;
        }
        p.home.find = false;
        if matches!(
            b,
            Button::Friends | Button::Exit | Button::NewChat | Button::Run(Op::Read(_, None))
        ) {
            self.activity_gives_way();
        }
        let p = &mut self.social;
        match b {
            Button::Drawer => {
                p.home.drawer = true;
                self.close_side();
            }
            // The rail's row and the lit conversations tile lead to the tab
            // last shown, a new conversation to everyone with the search
            // ready for a name.
            Button::Friends | Button::Exit | Button::NewChat => {
                self.go_friends();
                if *b == Button::NewChat {
                    let home = &mut self.social.home;
                    home.tab = Tab::All;
                    home.typing = true;
                    home.strip = None;
                }
            }
            Button::Server(i) => {
                if self.leave_direct() {
                    self.focus.focused = Some(Control::Server(*i))
                }
                self.activate(Control::Server(*i));
                return true;
            }
            Button::HideProfile => p.home.profile = None,
            Button::Profile(id) => p.home.profile = Some(id.clone()),
            Button::Tab(t) => {
                p.friends.menu = None;
                p.home.tab = *t;
                p.home.profile = None;
                p.home.strip = None;
                p.home.focus = focus;
            }
            Button::Find => p.home.find = true,
            Button::Input => {
                p.home.typing = p.conversation.is_none();
                self.give_field_keys(true);
            }
            _ => {
                // The lists keep the keyboard where it was while they wait,
                // and so does the row of another conversation.
                let row = matches!(b, Button::Run(Op::Read(_, None)));
                p.home.focus = focus.filter(|f| p.conversation.is_none() || row && f == b);
                return false;
            }
        }
        let p = &mut self.social;
        p.confirm = None;
        p.notice = "";
        self.settle();
        true
    }
}
