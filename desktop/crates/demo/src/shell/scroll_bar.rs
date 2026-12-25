//! The web's scrollbar beside the rail's list, the servers, the room's
//! messages and a call's tiles: 8 px of the width, taken only while the
//! content overflows, with a mark 3 px wide and at most 48 px long in the
//! middle of the thumb. The whole thumb can be dragged, and a press past it
//! moves a page.
use super::*;
use crate::editor::FieldBar;

pub(crate) const WIDTH: u32 = 8;

/// What scrolls in the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Scrolled {
    Rail,
    Servers,
    /// The open room's messages.
    Room,
    /// The call's tiles, in its room or in its own window.
    Stage,
}
/// What the pointer does to the bars.
#[derive(Default)]
pub(super) struct Bars {
    /// The thumb held, and how far below its top.
    held: Option<(Scrolled, i32)>,
    seen: Option<(Scrolled, bool)>,
    /// The same of an open message field.
    field: Option<FieldBar>,
}

/// One bar: the box it scrolls, the height of what is in it and how far
/// down that is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Bar {
    pub view: Rect,
    pub tall: i32,
    pub at: i32,
}
/// The bar of a layer that follows the pointer by itself, now at `at`.
/// `held` is how far below its top the thumb is held. None for an event
/// that is not the bar's, else where the content goes, if it does.
pub(crate) fn pull(
    bar: Option<Bar>,
    held: &mut Option<i32>,
    e: &Event,
    at: Option<(i32, i32)>,
) -> Option<Option<i32>> {
    if let Some(grab) = *held {
        return match e {
            Event::Move(_, y) => Some(bar.map(|bar| bar.under(y - grab))),
            // Out of the window it still holds.
            Event::Leave => Some(None),
            Event::Up | Event::Down | Event::Blur => {
                *held = None;
                matches!(e, Event::Up).then_some(None)
            }
            _ => None,
        };
    }
    let (Event::Down, Some(bar), Some((x, y))) = (e, bar, at) else {
        return None;
    };
    if !bar.track().contains(x, y) {
        return None;
    }
    if !bar.thumb().contains(x, y) {
        return Some(Some(bar.paged(y)));
    }
    *held = Some(y - bar.thumb().y);
    Some(None)
}

/// How long the thumb is in a `track` of a scrollbar over `high` pixels, to
/// the nearest one.
pub(crate) const fn thumb_in(track: i32, high: i32) -> i32 {
    (2 * track * track + high) / (2 * high)
}
/// Where the mark begins in a thumb `long` pixels long, and how long it is.
/// The half a pixel that its middle may ask for goes over it, as in the
/// browser.
pub(crate) const fn mark_in(long: i32) -> (i32, i32) {
    let mark = if long < 48 { long } else { 48 };
    ((long - mark + 1) / 2, mark)
}

impl Bar {
    /// The bar once the content overflows its box.
    pub fn over(self) -> Option<Self> {
        let v = self.view;
        (self.most() > 0 && v.width > WIDTH && v.height > 0).then_some(self)
    }
    fn most(&self) -> i32 {
        self.tall - self.view.height as i32
    }
    pub fn track(&self) -> Rect {
        let v = self.view;
        Rect::new(v.x + (v.width - WIDTH) as i32, v.y, WIDTH, v.height)
    }
    /// As long as the share in view.
    pub fn thumb(&self) -> Rect {
        let track = self.track();
        let high = track.height as f32;
        let long = (high * high / self.tall as f32).round().max(1.);
        let down = self.at as f32 * (high - long) / self.most() as f32;
        Rect::new(track.x, track.y + down as i32, WIDTH, long as u32)
    }
    pub fn mark(&self) -> Rect {
        let thumb = self.thumb();
        let (down, long) = mark_in(thumb.height as i32);
        Rect::new(thumb.x + 3, thumb.y + down, 3, long as u32)
    }
    /// How far the content is scrolled with the thumb's top at `y`.
    pub fn under(&self, y: i32) -> i32 {
        let (track, thumb) = (self.track(), self.thumb());
        let run = (track.height - thumb.height).max(1) as f32;
        let at = (y - track.y) as f32 * self.most() as f32 / run;
        (at.round() as i32).clamp(0, self.most())
    }
    /// A page towards `y`: seven eighths of the view.
    pub fn paged(&self, y: i32) -> i32 {
        let page = self.view.height as i32 * 7 / 8;
        let by = if y < self.thumb().y { -page } else { page };
        (self.at + by).clamp(0, self.most())
    }
}

impl ChatScene {
    /// The rail's list inside its edge line, which the drawer does not have.
    fn rail_box(&self) -> Rect {
        let g = &self.geometry;
        let line = u32::from(g.w >= 768);
        Rect::new(
            g.rail.x,
            g.rail.y,
            g.rail.width.saturating_sub(line),
            g.rail.height,
        )
    }
    /// Where the rail's rows stand across it, and the height 0 of its
    /// content on the screen. `tall` rows leave room for the scrollbar.
    pub(super) fn rail_column(&self, tall: i32) -> Rect {
        let v = self.rail_box();
        let bar = if tall > v.height as i32 { WIDTH } else { 0 };
        let y = v.y - self.shell.rail_y;
        Rect::new(v.x + 8, y, v.width.saturating_sub(16 + bar), 0)
    }
    /// How far left the server tiles move for their scrollbar.
    pub(crate) fn servers_shift(&self) -> i32 {
        i32::from(self.scroll_bar(Scrolled::Servers).is_some()) * WIDTH as i32 / 2
    }
    /// None while everything fits.
    pub(crate) fn scroll_bar(&self, what: Scrolled) -> Option<Bar> {
        let (view, tall, at) = match what {
            Scrolled::Rail => (self.rail_box(), self.nav(|_, _| {}), self.shell.rail_y),
            Scrolled::Servers => {
                let clip = self.server_clip();
                (
                    Rect::new(clip.x, clip.y, clip.width.saturating_sub(1), clip.height),
                    self.shell.servers.len() as i32 * 56,
                    self.shell.server_y,
                )
            }
            Scrolled::Room => {
                let t = &self.room().timeline;
                let px = |y: u64| i32::try_from(y).unwrap_or(i32::MAX);
                (self.geometry.viewport, px(t.full_height()), px(t.offset()))
            }
            Scrolled::Stage => self.stage_scrolled()?,
        };
        Bar { view, tall, at }.over()
    }
    pub(super) fn scroll_to(&mut self, what: Scrolled, at: i32) {
        match what {
            Scrolled::Rail => self.shell.rail_y = at,
            Scrolled::Servers => self.shell.server_y = at,
            Scrolled::Room => {
                self.stop_glide();
                self.rooms[self.active].timeline.scroll_to(at as u64);
                self.scrolled();
            }
            Scrolled::Stage => self.scroll_stage(at),
        }
    }
    /// Whether a thumb is held. The browser keeps the pointer on the bar
    /// until then: nothing lights under it.
    pub(crate) fn bar_held(&self) -> bool {
        self.shell.bars.held.is_some() || self.code_thumb.is_some()
    }
    /// The bar whose box is under the pointer, and whether that is its
    /// thumb.
    fn pointed_bar(&self) -> Option<(Scrolled, bool)> {
        let (x, y) = self.pointer?;
        let all = [
            Scrolled::Stage,
            Scrolled::Room,
            Scrolled::Rail,
            Scrolled::Servers,
        ];
        all.into_iter()
            .filter(|&what| match what {
                Scrolled::Stage => self.stage_pointed(),
                // The call's own window has nothing else.
                _ if self.in_popout() => false,
                _ if self.page_pointer().is_none() => false,
                Scrolled::Room => self.over_transcript(x, y),
                Scrolled::Rail => self.rail_shown(),
                Scrolled::Servers => self.rail_shown() && !self.overlay(),
            })
            .find_map(|what| {
                let bar = self.scroll_bar(what)?;
                bar.view
                    .contains(x, y)
                    .then(|| (what, bar.thumb().contains(x, y)))
            })
    }
    /// The box under the pointer that has a bar.
    pub(crate) fn pointed_view(&self) -> Option<Rect> {
        let (what, _) = self.pointed_bar()?;
        self.scroll_bar(what).map(|bar| bar.view)
    }
    /// After a move of the pointer: whether a bar looks different now.
    pub(crate) fn bars_changed(&mut self) -> bool {
        let (seen, field) = (self.pointed_bar(), self.lit_field_bar(self.cursor_over()));
        let was = std::mem::replace(&mut self.shell.bars.seen, seen);
        was != seen || std::mem::replace(&mut self.shell.bars.field, field) != field
    }
    /// Drags the thumb and turns pages.
    pub(super) fn bar_event(&mut self, e: &Event) -> bool {
        if let Some((what, grab)) = self.shell.bars.held {
            match e {
                Event::Move(x, y) => {
                    self.pointer = Some((*x, *y));
                    if let Some(bar) = self.scroll_bar(what) {
                        self.scroll_to(what, bar.under(y - grab));
                    }
                    return true;
                }
                Event::Up | Event::Down | Event::Blur | Event::Key(Key::Escape) => {
                    self.shell.bars.held = None;
                    self.focus.hovered = self.hit();
                    self.bars_changed();
                    return matches!(e, Event::Up);
                }
                _ => return false,
            }
        }
        if !matches!(e, Event::Down) || !self.in_popout() && self.hit().is_some() {
            return false;
        }
        let (Some((what, on_thumb)), Some((x, y))) = (self.pointed_bar(), self.pointer) else {
            return false;
        };
        let Some(bar) = self.scroll_bar(what).filter(|b| b.track().contains(x, y)) else {
            return false;
        };
        if on_thumb {
            self.shell.bars.held = Some((what, y - bar.thumb().y));
        } else {
            self.scroll_to(what, bar.paged(y));
            if !self.in_popout() {
                let window = Turned::Window(what);
                self.shell.turning.hold(window, bar, false, y)
            }
        }
        true
    }
    /// The rail's mark, the room's and the call's show under the pointer or
    /// while the keyboard is among the rows, as `:hover` and `:focus-within`
    /// have it; the servers' always.
    pub(crate) fn bar_shown(&self, what: Scrolled) -> bool {
        let inside = |c: Control| match what {
            Scrolled::Rail => matches!(
                c,
                Events
                    | Group(_)
                    | Channel(_)
                    | Voice(_)
                    | VoiceGroup
                    | ThreadList(_)
                    | ThreadRow(..)
                    | Occupant(..)
                    | ChannelCog(_)
                    | VoiceCog(_)
                    | VoiceMark(_)
                    | RailSettings(Some(_))
            ),
            Scrolled::Servers => true,
            Scrolled::Stage => false,
            Scrolled::Room => {
                transcript::entry_of(c).is_some()
                    || matches!(
                        c,
                        Control::Older
                            | Control::RowAt(_)
                            | Control::More(_)
                            | Control::Preview(..)
                            | Control::Clip(..)
                            | Control::Picture(..)
                            | Control::Fetch(..)
                    )
            }
        };
        what == Scrolled::Servers
            || self.shell.bars.held.is_some_and(|h| h.0 == what)
            || self.pointed_bar().is_some_and(|p| p.0 == what)
            || self.focus.focused.is_some_and(inside) && !self.keys_in_pop()
            || what == Scrolled::Stage && self.stage_tiles_keyed()
    }
    pub(crate) fn paint_scroll_bar(&self, s: &mut Surface, what: Scrolled) {
        if !self.bar_shown(what) {
            return;
        }
        let held = self.shell.bars.held.is_some_and(|h| h.0 == what);
        let over = self.pointed_bar().filter(|p| p.0 == what);
        let Some(bar) = self.scroll_bar(what) else {
            return;
        };
        let ink = if held || over.is_some_and(|p| p.1) {
            self.appearance.tones.line_strong
        } else {
            LINE
        };
        s.fill(bar.mark(), ink);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bar(at: i32) -> Bar {
        Bar {
            view: Rect::new(68, 52, 247, 670),
            tall: 808,
            at,
        }
    }

    #[test]
    fn the_thumb_and_its_mark_stand_where_the_browser_puts_them() {
        assert_eq!(bar(0).thumb(), Rect::new(307, 52, 8, 556));
        assert_eq!(bar(0).mark(), Rect::new(310, 306, 3, 48));
        assert_eq!(bar(37).mark().y, 336);
        assert_eq!(bar(138).mark().y, 420);
        // A half over the mark is a whole pixel over it: 670 of 676 leave
        // a thumb of 664, and 670 of 677 one of 663.
        assert_eq!([664, 663].map(mark_in), [(308, 48), (308, 48)]);
        assert_eq!([676, 677].map(|high| thumb_in(670, high)), [664, 663]);
        // A thumb shorter than the mark is all mark.
        let long = Bar {
            tall: 20_000,
            ..bar(0)
        };
        assert_eq!(long.mark().height, long.thumb().height);
    }

    #[test]
    fn a_thumb_let_go_where_it_was_taken_scrolls_nothing() {
        for at in [0, 37, 138] {
            let b = bar(at);
            assert!((b.under(b.thumb().y) - at).abs() <= 1);
        }
        assert_eq!(bar(0).under(9999), 138);
        assert_eq!(bar(100).under(-9999), 0);
        assert_eq!((bar(0).paged(700), bar(138).paged(52)), (138, 0));
    }

    /// A rail longer than its window, with a channel for every name.
    fn scene(count: usize) -> ChatScene {
        let names: Vec<_> = (0..count).map(|i| format!("kanał-{i}")).collect();
        let mut s = ChatScene::connected(1280, 600, "Test".into(), "Ja".into(), names);
        s.channels(vec![Default::default(); count]);
        s
    }
    fn row(s: &ChatScene) -> Rect {
        let mut found = None;
        s.nav(|c, r| {
            if c == Channel(0) {
                found = Some(r)
            }
        });
        found.unwrap()
    }

    #[test]
    fn rows_give_up_eight_pixels_once_the_rail_scrolls() {
        assert_eq!(
            row(&scene(2)),
            Rect {
                width: 231,
                ..row(&scene(2))
            }
        );
        assert_eq!(row(&scene(40)).width, 223);
        assert!(scene(2).scroll_bar(Scrolled::Rail).is_none());
    }

    #[test]
    fn the_thumb_drags_the_rail_and_a_press_past_it_turns_a_page() {
        let mut s = scene(40);
        let bar = s.scroll_bar(Scrolled::Rail).unwrap();
        let (thumb, track) = (bar.thumb(), bar.track());
        let x = thumb.x + 4;
        s.event(Event::Move(x, thumb.y + 10), 0);
        s.event(Event::Down, 0);
        s.event(Event::Move(x + 300, thumb.y + 60), 10);
        assert_eq!(s.shell.rail_y, bar.under(thumb.y + 50));
        assert!(s.shell.rail_y > 0);
        s.event(Event::Up, 20);
        // The pointer lets go: moving on scrolls nothing.
        let at = s.shell.rail_y;
        s.event(Event::Move(x, thumb.y + 90), 30);
        assert_eq!(s.shell.rail_y, at);
        s.shell.rail_y = 0;
        s.event(Event::Move(x, track.y + track.height as i32 - 2), 40);
        s.event(Event::Down, 40);
        s.event(Event::Up, 41);
        assert_eq!(
            s.shell.rail_y,
            bar.most().min(bar.view.height as i32 * 7 / 8)
        );
    }

    /// Every row as high as the column of now makes it.
    fn measured(s: &ChatScene) -> bool {
        let (column, style) = (s.geometry.column(), s.appearance.style);
        let room = s.room();
        (0..room.messages.len())
            .all(|i| room.timeline.tall(i) == room.messages[i].height(column, style))
    }

    #[test]
    fn messages_give_up_eight_pixels_while_they_overflow() {
        // Under 1024 px the words fill the whole column.
        let mut s = ChatScene::new(900, 600, 12);
        let (wide, column) = (s.entry_rect(0).width, s.geometry.column());
        assert!(s.scroll_bar(Scrolled::Room).is_some() && measured(&s));
        s.resize(900, 6000);
        assert!(s.scroll_bar(Scrolled::Room).is_none() && measured(&s));
        assert_eq!(s.entry_rect(0).width, wide + 8);
        assert_eq!(s.geometry.column(), column + 8);
        s.resize(900, 600);
        assert_eq!((s.entry_rect(0).width, measured(&s)), (wide, true));
        assert!(s.room().following());
    }

    #[test]
    fn a_held_thumb_scrolls_the_room_and_lights_no_message() {
        let mut s = ChatScene::new(1280, 720, 200);
        let bar = s.scroll_bar(Scrolled::Room).unwrap();
        let (thumb, x) = (bar.thumb(), bar.track().x + 4);
        assert_eq!(
            thumb.y + thumb.height as i32,
            bar.track().y + bar.track().height as i32
        );
        assert!(!s.bar_shown(Scrolled::Room));
        s.event(Event::Move(x, thumb.y), 0);
        assert!(s.bar_shown(Scrolled::Room));
        s.event(Event::Down, 0);
        // Off the bar to the left, over the messages.
        let ways = [120, 140, 160, 180, 200];
        for up in ways {
            s.event(Event::Move(x - 300, thumb.y - up), 10);
            let at = bar.under(thumb.y - up) as u64;
            assert_eq!(s.room().timeline.offset(), at);
            assert_eq!(s.washed_entries(), [None; 2]);
        }
        s.event(Event::Up, 20);
        assert!(ways.iter().any(|up| {
            s.event(Event::Move(x - 300, thumb.y - up), 30);
            s.washed_entries()[1].is_some()
        }));
    }

    /// A reader finds only the rows on the screen. The one it goes to brings
    /// what stands beside it into view, so it gets to every row.
    #[test]
    fn a_reader_gets_to_the_rows_scrolled_out_of_view() {
        use crate::accessibility::{Target, read_through};
        // The members as faces only, and whole.
        for width in [1280, 1440] {
            let mut s = scene(40);
            s.resize(width, 600);
            s.servers((0..30).map(|i| format!("Serwer {i}")).collect(), 0);
            let people = (0..40).map(|i| (format!("o{i}"), format!("Osoba {i}"), i < 20));
            s.members(people.collect());
            s.voice = Some(stellarr_client::voice::fixture());
            s.activate(Voice(0));
            s.voice_update(stellarr_client::voice::Update::Connected(1));
            s.voice.as_mut().unwrap().fixture_crowd(13, 0);
            s.refresh();
            let mut rows = vec![];
            s.nav(|c, _| rows.push(c));
            assert!(rows.len() > 40 + 13, "{rows:?}");
            let mut walk = |own: &dyn Fn(Control) -> bool, all: usize| {
                for back in [false, true] {
                    s.focus.focused = None;
                    let of = |t: &Target| matches!(t, Target::Shell(c) if own(*c));
                    let names = read_through(&mut s, back, of);
                    assert_eq!(names.len(), all, "{width} {back} {names:?}");
                }
            };
            walk(&|c| matches!(c, Server(_)), 30);
            walk(&|c| matches!(c, Person(_)), 40);
            walk(&|c| rows.contains(&c), rows.len());
        }
    }
}
