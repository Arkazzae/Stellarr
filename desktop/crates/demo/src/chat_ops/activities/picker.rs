//! The picker: a sheet with the categories on the left and the cards on the
//! right, as the web client lays it out; on a phone-sized window the
//! categories are a row over one card to a row.
use super::*;
use crate::appearance::blend;
use layout::Layout;
use stellarr_client::social::Op as SocialOp;

mod access;
mod layout;
mod paint;
mod search;
#[cfg(test)]
mod tests;

/// The picker's own order of categories, the rest go under "other".
const CATEGORIES: [&str; 6] = ["games", "party", "drawing", "media", "quiz", "tools"];
/// A search field from this many activities.
const SEARCH_FROM: usize = 4;
/// Where the instance's owner adds activities, on its own web address.
const COCKPIT: &str = "/cockpit/activities";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Target {
    Close,
    Search,
    Group(usize),
    Retry,
    Join,
    /// Close your own activity running in the background.
    Stop,
    /// Back to your own activity.
    Show,
    Card(usize),
    Solo(usize),
    Clear,
    /// Nothing to pick: write to the instance's owner, or, for the owner,
    /// the way to the instance's panel.
    Write,
    Cockpit,
}
/// The scroll bar the pointer holds.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Grip {
    Cards,
    Column,
}

pub(super) struct Failure {
    /// The server's answer, 0 where none came, and why in words.
    status: u16,
    reason: &'static str,
    pub(super) count: u32,
    /// None until the next tick schedules the retry.
    pub(super) retry_at: Option<u64>,
}
/// 3, 6, 12, 24 and then 30 seconds.
pub(super) fn retry_delay(count: u32) -> u64 {
    (3000u64 << count.saturating_sub(1).min(4)).min(30_000)
}

pub(super) struct Picker {
    pub(super) place: String,
    pub(super) channel: String,
    pub(super) library: Option<Library>,
    pub(super) failure: Option<Failure>,
    pub(super) loading: bool,
    /// When to ask for the list without being asked.
    pub(super) due: Option<u64>,
    /// Why the server refused a card a moment ago, by install.
    pub(super) refused: Vec<(String, &'static str)>,
    pub(super) query: Draft,
    preedit: String,
    pub(super) group: usize,
    pub(super) scroll: u32,
    /// How far the categories are moved: sideways in their row on a narrow
    /// screen, up in a column too low for them.
    pub(super) shift: u32,
    pub(super) focus: Option<Target>,
    pressed: Option<Target>,
    /// The scroll bar the pointer carries, and by which row of its thumb.
    grip: Option<(Grip, i32)>,
    /// The connection is gone; the list is asked for again once it is back.
    pub(super) offline: bool,
    /// Opened by the host to swap the channel's activity for another.
    pub(super) change: bool,
    /// The question before a swap, over the picker.
    pub(super) swap: Option<swap::Swap>,
}
impl Picker {
    pub(super) fn new(place: String, channel: String) -> Self {
        Self {
            place,
            channel,
            library: None,
            failure: None,
            loading: true,
            due: None,
            refused: vec![],
            query: Draft::default(),
            preedit: String::new(),
            group: 0,
            scroll: 0,
            shift: 0,
            focus: None,
            pressed: None,
            grip: None,
            offline: false,
            change: false,
            swap: None,
        }
    }
    pub(super) fn voice(&self) -> bool {
        self.place != PERSONAL
    }
    pub(super) fn listed(&mut self, library: Library) {
        self.library = Some(library);
        self.failure = None;
        self.loading = false;
        self.group = self.group.min(self.tabs().len().saturating_sub(1));
    }
    pub(super) fn failed(&mut self, status: u16, reason: &'static str) {
        self.loading = false;
        let count = self.failure.as_ref().map_or(0, |f| f.count) + 1;
        self.failure = Some(Failure {
            status,
            reason,
            count,
            retry_at: None,
        });
    }
    pub(super) fn refuse(&mut self, install: String, reason: &'static str) {
        self.refused.retain(|(i, _)| *i != install);
        self.refused.push((install, reason));
    }
    pub(super) fn entries(&self) -> &[Entry] {
        self.library.as_ref().map_or(&[], |l| &l.activities)
    }
    /// "all", the categories present in order, and "other" for the unsorted.
    pub(super) fn tabs(&self) -> Vec<&'static str> {
        let e = self.entries();
        let has = |c: &str| {
            e.iter().any(|e| {
                e.categories
                    .as_ref()
                    .is_some_and(|k| k.iter().any(|k| k == c))
            })
        };
        let groups: Vec<_> = CATEGORIES.into_iter().filter(|c| has(c)).collect();
        if groups.is_empty() {
            return vec![];
        }
        let unsorted = e
            .iter()
            .any(|e| e.categories.as_ref().is_none_or(Vec::is_empty));
        let mut tabs = vec!["all"];
        tabs.extend(groups);
        if unsorted {
            tabs.push("other")
        }
        tabs
    }
    fn current(&self) -> &'static str {
        self.tabs().get(self.group).copied().unwrap_or("all")
    }
    fn in_group(e: &Entry, group: &str) -> bool {
        let c = e.categories.as_deref().unwrap_or_default();
        match group {
            "all" => true,
            "other" => c.is_empty(),
            g => c.iter().any(|k| k == g),
        }
    }
    /// The cards shown, as indices into the library.
    pub(super) fn shown(&self) -> Vec<usize> {
        let needle = self.query.body.trim().to_lowercase();
        let group = self.current();
        self.entries()
            .iter()
            .enumerate()
            .filter(|(_, e)| Self::in_group(e, group))
            .filter(|(_, e)| {
                needle.is_empty()
                    || format!(
                        "{} {} {}",
                        e.name,
                        e.summary(),
                        e.author.as_ref().map_or("", |a| a.name.as_str())
                    )
                    .to_lowercase()
                    .contains(&needle)
            })
            .map(|(i, _)| i)
            .collect()
    }
    fn refusal(&self, install: &str) -> Option<&'static str> {
        self.refused
            .iter()
            .find(|(i, _)| i == install)
            .map(|(_, r)| *r)
    }
}

fn group_name(key: &str) -> &'static str {
    match key {
        "all" => web!("activities.category.all"),
        "games" => web!("activities.category.games"),
        "party" => web!("activities.category.party"),
        "drawing" => web!("activities.category.drawing"),
        "media" => web!("activities.category.media"),
        "quiz" => web!("activities.category.quiz"),
        "tools" => web!("activities.category.tools"),
        _ => web!("activities.category.other"),
    }
}
/// How many it takes and holds, from `minPlayers` and `seats`.
pub(super) fn players(min: Option<usize>, max: Option<usize>) -> String {
    use language::Locale::*;
    let pl_one = |n: usize| n == 1;
    match (min, max) {
        (Some(a), Some(b)) if a == b => language::counted(
            b as u64,
            ["gracz", "gracze", "graczy"],
            ["player", "players"],
            ["Spieler", "Spieler"],
        ),
        (Some(a), Some(b)) => tr_fmt!("{}–{} graczy", "{}–{} players", "{}–{} Spieler", a, b),
        (None, Some(b)) => match language::current() {
            Pl => format!("Do {b} {}", if pl_one(b) { "gracza" } else { "graczy" }),
            En => format!("Up to {b} {}", if b == 1 { "player" } else { "players" }),
            De => format!("Bis zu {b} Spieler"),
        },
        (Some(a), None) => match language::current() {
            Pl => format!("Od {a} {}", if pl_one(a) { "gracza" } else { "graczy" }),
            En => format!("{a}+ players"),
            De => format!("Ab {a} Spieler"),
        },
        (None, None) => web!("activities.players.any").into(),
    }
}
fn voice_only(names: &[String]) -> String {
    let n = names.len();
    let list = listed(names);
    match language::current() {
        language::Locale::Pl if n == 1 => format!("{list} działa tylko na kanale głosowym."),
        language::Locale::Pl => format!("{list} działają tylko na kanale głosowym."),
        language::Locale::En if n == 1 => format!("{list} only works in a voice channel."),
        language::Locale::En => format!("{list} only work in a voice channel."),
        language::Locale::De if n == 1 => format!("{list} arbeitet nur in einem Sprachkanal."),
        language::Locale::De => format!("{list} arbeiten nur in einem Sprachkanal."),
    }
}

impl ChatScene {
    pub(super) fn picker_cursor(&self) -> Cursor {
        if let Some((words, asking)) = self.swap_asked() {
            return words.cursor(&asking, self.screen(), self.pointer);
        }
        let layout = self.picker_layout();
        let held = self
            .activity
            .picker
            .as_deref()
            .is_some_and(|p| p.grip.is_some());
        match self.pointer.and_then(|xy| layout.hit(xy)) {
            _ if held => Cursor::Default,
            Some(Target::Search) => Cursor::Text,
            Some(Target::Close)
                if self
                    .pointer
                    .is_some_and(|(x, y)| !layout.sheet.contains(x, y)) =>
            {
                Cursor::Default
            }
            Some(Target::Card(i)) if self.card_inert(i) => Cursor::Default,
            Some(_) => Cursor::Pointer,
            None => Cursor::Default,
        }
    }
    /// Whether what is typed goes to the search.
    pub(crate) fn activity_search_keys(&self) -> bool {
        let picker = self.activity.picker.as_deref();
        picker.is_some_and(|p| p.focus == Some(Target::Search))
    }
    fn card_inert(&self, i: usize) -> bool {
        let entry = self
            .activity
            .picker
            .as_deref()
            .and_then(|p| p.entries().get(i));
        entry.is_none_or(|e| self.unsupported(e).is_some())
    }
    /// The connection to the server is down.
    pub(super) fn activity_offline(&self) -> bool {
        self.live.as_ref().is_some_and(|l| l.reconnecting)
    }
    /// The list is the last one that came, and the server no longer stands
    /// behind it.
    fn picker_stale(&self, p: &Picker) -> bool {
        p.library.is_some() && (p.failure.is_some() || self.activity_offline())
    }
    pub(super) fn picker_event(&mut self, event: &Event) {
        if self
            .activity
            .picker
            .as_deref()
            .is_some_and(|p| p.swap.is_some())
        {
            self.swap_event(event);
            return;
        }
        let layout = self.picker_layout();
        let pointer = self.pointer;
        let p = self.activity.picker.as_deref_mut().unwrap();
        if held_bar(p, &layout, event, pointer) {
            if let Event::Move(x, y) = event {
                self.pointer = Some((*x, *y));
            }
            return;
        }
        let mut fire = None;
        let old = p.query.body.clone();
        match event {
            Event::Move(x, y) => {
                self.pointer = Some((*x, *y));
                if p.pressed == Some(Target::Search) {
                    p.point(&mut self.clicks, &layout, *x, true)
                }
            }
            Event::Leave => self.pointer = None,
            Event::Blur => {
                p.pressed = None;
                p.grip = None;
            }
            Event::Scroll(d) => match layout.strip {
                Some((row, most)) if pointer.is_some_and(|(x, y)| row.contains(x, y)) => {
                    p.shift = (i64::from(p.shift.min(most)) + d).clamp(0, i64::from(most)) as u32
                }
                _ => {
                    p.scroll = (i64::from(p.scroll) + d).clamp(0, layout.max_scroll() as i64) as u32
                }
            },
            Event::Down => {
                p.pressed = pointer.and_then(|xy| layout.hit(xy));
                if let (Some(Target::Search), Some((x, _))) = (p.pressed, pointer) {
                    p.focus = p.pressed;
                    p.point(&mut self.clicks, &layout, x, false)
                }
            }
            Event::Up => {
                fire = p
                    .pressed
                    .take()
                    .filter(|t| pointer.and_then(|xy| layout.hit(xy)) == Some(*t))
            }
            Event::Key(Key::Escape) => {
                self.activity.picker = None;
                return;
            }
            Event::Tab { reverse } => {
                let order: Vec<_> = layout.targets().into_iter().map(|(t, _)| t).collect();
                let at = p.focus.and_then(|f| order.iter().position(|t| *t == f));
                let n = order.len();
                p.focus = Some(match (at, reverse) {
                    (None, false) => order[0],
                    (None, true) => order[n - 1],
                    (Some(i), false) => order[(i + 1) % n],
                    (Some(i), true) => order[(i + n - 1) % n],
                });
                reveal(p, &layout);
            }
            Event::Key(Key::Enter | Key::Submit) if p.focus != Some(Target::Search) => {
                fire = p.focus
            }
            Event::Text(t) if t == " " && p.focus.is_some_and(|f| f != Target::Search) => {
                fire = p.focus
            }
            Event::Text(t) if layout.search.is_some() => {
                p.focus = Some(Target::Search);
                let room = 64usize.saturating_sub(p.query.body.chars().count());
                p.query.insert(
                    &t.chars()
                        .filter(|c| !c.is_control())
                        .take(room)
                        .collect::<String>(),
                );
                p.preedit.clear();
            }
            Event::Preedit(s) if layout.search.is_some() => p.preedit = s.clone(),
            Event::Key(Key::Down) if p.focus == Some(Target::Search) => {
                let first = layout.content.cards.first();
                p.focus = first.map(|c| Target::Card(c.index));
                reveal(p, &layout);
            }
            Event::Key(k) | Event::Extend(k) if p.focus == Some(Target::Search) => {
                let extend = matches!(event, Event::Extend(_));
                let copied = p.query.key_at(Rect::default(), Hand::ONE, *k, extend);
                self.action = copied.map(Action::Copy).or(self.action.take());
            }
            Event::Key(k @ (Key::Left | Key::Right | Key::Up | Key::Down)) => {
                let cards = layout.content.cards.iter();
                let cards: Vec<_> = cards.map(|c| (c.index, c.rect)).collect();
                if let Some(Target::Card(i)) = p.focus
                    && let Some(at) = cards.iter().position(|(c, _)| *c == i)
                {
                    let cols = cards
                        .iter()
                        .filter(|(_, r)| r.y == cards[0].1.y)
                        .count()
                        .max(1);
                    let next = match k {
                        Key::Left => at.checked_sub(1),
                        Key::Right => Some(at + 1),
                        Key::Up => at.checked_sub(cols),
                        _ => Some(at + cols),
                    };
                    if let Some((c, _)) = next.and_then(|n| cards.get(n)) {
                        p.focus = Some(Target::Card(*c));
                    }
                } else if let Some((c, _)) = cards.first() {
                    p.focus = Some(Target::Card(*c));
                }
                reveal(p, &layout);
            }
            _ => {}
        }
        if p.query.body != old {
            p.scroll = 0;
            if !matches!(p.focus, Some(Target::Search)) {
                p.focus = Some(Target::Search);
            }
        }
        if let Some(t) = fire {
            self.picker_fire(t)
        }
    }
    fn picker_fire(&mut self, t: Target) {
        let Some(p) = self.activity.picker.as_deref_mut() else {
            return;
        };
        p.focus = Some(t);
        match t {
            Target::Close => self.activity.picker = None,
            Target::Search => {}
            Target::Group(i) => {
                p.group = i;
                p.scroll = 0;
            }
            Target::Retry => {
                if !p.loading {
                    p.loading = true;
                    p.due = None;
                    self.action = Some(Action::Chat(
                        self.active,
                        Op::Activity(Request::List(p.place.clone())),
                    ));
                }
            }
            Target::Write => {
                let owner = p.library.as_ref().and_then(|l| l.owner.as_ref());
                let owner = owner.map(|o| o.id.clone());
                self.activity.picker = None;
                if let Some(id) = owner {
                    self.write_to(id);
                }
            }
            Target::Cockpit => self.action = Some(Action::OpenWeb(COCKPIT.into())),
            Target::Clear => {
                p.query = Draft::default();
                p.focus = Some(Target::Search);
            }
            // The picker goes at once; the call's bar shows the way in.
            Target::Join => {
                self.activity.picker = None;
                self.join_live_activity();
            }
            Target::Stop => self.leave_on(Side::Own),
            Target::Show => {
                let side = Side::of(&p.place);
                self.show_activity(side)
            }
            Target::Card(i) => self.choose_card(i, false),
            Target::Solo(i) => self.choose_card(i, true),
        }
    }
    /// Opens the conversation with a person on the messages side.
    fn write_to(&mut self, id: String) {
        if self.shell.members.iter().any(|m| m.id == id) {
            self.relationship(id.clone(), SocialOp::Open(id));
        } else {
            self.activate(Control::Social);
            self.action = Some(Action::Social(SocialOp::Open(id)));
        }
    }
    fn choose_card(&mut self, i: usize, solo: bool) {
        let Some(p) = self.activity.picker.as_deref() else {
            return;
        };
        let Some(entry) = p.entries().get(i).cloned() else {
            return;
        };
        let busy = self.activity.launching.is_some() || self.picker_stale(p);
        if self.unsupported(&entry).is_some() || busy {
            return;
        }
        let place = if solo {
            PERSONAL.to_owned()
        } else {
            p.place.clone()
        };
        let here = self.activity.sessions.at(&place);
        if here.is_some_and(|s| s.handle.install == entry.install) {
            self.show_activity(Side::of(&place));
            return;
        }
        if p.change && !solo && here.is_some() {
            self.activity.picker.as_deref_mut().unwrap().swap = Some(swap::Swap::new(entry));
            return;
        }
        self.launch(place, &entry)
    }
    /// Bring the activity on a side back and close the picker.
    pub(super) fn show_activity(&mut self, side: Side) {
        self.activity.picker = None;
        let own = self.activity.sessions.on(Side::Own);
        if side == Side::Own && own.is_some_and(|s| s.mode == Mode::Hidden) {
            self.show_window();
        }
        if let Some(s) = self.activity.sessions.on_mut(side) {
            s.focused = true;
        }
        self.focus.focused = None;
    }
}
/// The scroll bars: a press on a thumb carries it, one beside it goes a page
/// that way.
fn held_bar(p: &mut Picker, l: &Layout, event: &Event, pointer: Option<(i32, i32)>) -> bool {
    let bars = [(Grip::Cards, l.bar), (Grip::Column, l.column)];
    let bars = bars.into_iter().filter_map(|(g, b)| Some((g, b?)));
    let scroll = |p: &mut Picker, grip: Grip, to: u32| match grip {
        Grip::Cards => p.scroll = to,
        Grip::Column => p.shift = to,
    };
    match event {
        Event::Down => {
            for (grip, bar) in bars {
                let on = |r: Rect| pointer.filter(|(x, y)| r.contains(*x, *y));
                if let Some((_, y)) = on(bar.thumb) {
                    p.grip = Some((grip, y - bar.thumb.y));
                    return true;
                }
                if let Some((_, y)) = on(bar.track) {
                    let page = bar.thumb.height as i32;
                    let up = y < bar.thumb.y;
                    let to = bar.thumb.y + if up { -page } else { page };
                    scroll(p, grip, bar.at(to));
                    return true;
                }
            }
            false
        }
        Event::Move(_, y) => {
            let Some((grip, from)) = p.grip else {
                return false;
            };
            for (g, bar) in bars {
                if g == grip {
                    scroll(p, grip, bar.at(y - from));
                }
            }
            true
        }
        Event::Up => p.grip.take().is_some(),
        _ => false,
    }
}
/// Scrolls the focused target into the cards' column, or a category into
/// its row or column.
fn reveal(p: &mut Picker, l: &Layout) {
    let Some(f) = p.focus else { return };
    let Some((_, r)) = l.targets().into_iter().find(|(t, _)| *t == f) else {
        return;
    };
    match f {
        Target::Close => {}
        Target::Search if l.small || l.strip.is_none() => {}
        Target::Search | Target::Group(_) => {
            let Some((row, most)) = l.strip else { return };
            let (from, to, start, end) = if l.small {
                (r.x, r.x + r.width as i32, row.x, row.x + row.width as i32)
            } else {
                let (top, foot) = (row.y + 24, row.y + row.height as i32 - 24);
                (r.y, r.y + r.height as i32, top, foot)
            };
            let shift = p.shift.min(most) as i32;
            let by = if from < start {
                from - start
            } else {
                (to - end).max(0)
            };
            p.shift = (shift + by).clamp(0, most as i32) as u32;
        }
        _ => {
            let (top, foot) = (l.body.y + 4, l.body.y + l.body.height as i32 - 4);
            let below = r.y + r.height as i32 - foot;
            // One taller than the column shows its top.
            let by = if r.y < top || r.height as i32 > foot - top {
                r.y - top
            } else {
                below.max(0)
            };
            let at = p.scroll.min(l.max_scroll()) as i32 + by;
            p.scroll = at.clamp(0, l.max_scroll() as i32) as u32;
        }
    }
}
