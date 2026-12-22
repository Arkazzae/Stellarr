//! A press held beside the thumb of a scrollbar turns page after page, as in
//! Chrome (`Scrollbar::AutoscrollPressedPart`): the second one a quarter of a
//! second after the first, then one every 50 ms, until the thumb has come to
//! the pointer. Off the bar it waits, and goes on once the pointer is back.
use super::*;
use crate::select::List;
use crate::social::SideList;

const FIRST_MS: u64 = 250;
const NEXT_MS: u64 = 50;

/// What such a press scrolls.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Turned {
    /// A field that a message is written or rewritten in.
    Field,
    Window(Scrolled),
    Side(SideList),
    /// The channel's panel, and the thread open in it.
    Panel,
    Thread,
    /// A block of code: its list, its message and which of its blocks.
    Code(List, String, usize),
}
struct Held {
    what: Turned,
    /// The bar as the last page left it; one along the foot has right and
    /// down swapped.
    bar: Bar,
    across: bool,
    /// The press was before the thumb.
    back: bool,
}
#[derive(Default)]
pub(crate) struct Turning {
    at: Option<(i32, i32)>,
    held: Option<Held>,
    /// When the next page turns.
    due: Option<u64>,
}
impl Turning {
    /// Everything the window is given, before anything takes it.
    pub fn hear(&mut self, e: &Event, now: u64) {
        match e {
            Event::Move(x, y) => {
                self.at = Some((*x, *y));
                if self.held.is_some() {
                    self.due.get_or_insert(now + NEXT_MS);
                }
            }
            Event::Leave => self.at = None,
            Event::Down | Event::Up | Event::Blur => (self.held, self.due) = (None, None),
            _ => {}
        }
    }
    /// A press at `along` turned the first page of `bar`.
    pub fn hold(&mut self, what: Turned, bar: Bar, across: bool, along: i32) {
        self.held = Some(Held {
            what,
            back: along < bar.thumb().y,
            bar: Bar {
                at: bar.paged(along),
                ..bar
            },
            across,
        })
    }
    /// The press has been taken, by a bar or by something else.
    fn begin(&mut self, now: u64) {
        self.due = self.held.is_some().then_some(now + FIRST_MS)
    }
    pub fn due(&self) -> Option<u64> {
        self.due
    }
    /// What is to be scrolled now, whether aside and how far.
    fn next(&mut self, now: u64) -> Option<(Turned, bool, i32)> {
        self.due.take_if(|due| *due <= now)?;
        let (held, (x, y)) = (self.held.as_mut()?, self.at?);
        let (x, y) = if held.across { (y, x) } else { (x, y) };
        let thumb = held.bar.thumb();
        let beside = if held.back {
            y < thumb.y
        } else {
            y >= thumb.y + thumb.height as i32
        };
        if !beside || !held.bar.track().contains(x, y) {
            return None;
        }
        held.bar.at = held.bar.paged(y);
        self.due = Some(now + NEXT_MS);
        Some((held.what.clone(), held.across, held.bar.at))
    }
}

impl ChatScene {
    /// After a press: the page it turned may be the first of more.
    pub(crate) fn begin_turning(&mut self, now: u64) {
        if let Some((bar, across, along)) = self.field_track() {
            let field = Turned::Field;
            self.shell.turning.hold(field, bar, across, along)
        }
        self.shell.turning.begin(now)
    }
    /// Turns the next page once it is time. Whether it did.
    pub(crate) fn turning_tick(&mut self, now: u64) -> bool {
        let Some((what, across, to)) = self.shell.turning.next(now) else {
            return false;
        };
        match what {
            Turned::Field => self.turn_field(across, to),
            Turned::Window(what) => self.scroll_to(what, to),
            Turned::Side(list) => self.side_scroll_to(list, to),
            Turned::Panel => self.scroll_side_panel(to),
            Turned::Thread => self.scroll_thread_to(to),
            Turned::Code(list, row, block) => self.scroll_code_to((list, &row, block), across, to),
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_held_press_turns_pages_until_the_thumb_is_under_the_pointer() {
        let bar = Bar {
            view: Rect::new(0, 0, 200, 100),
            tall: 1000,
            at: 0,
        };
        let mut held = Turning::default();
        held.hear(&Event::Move(196, 40), 0);
        held.hear(&Event::Down, 0);
        held.hold(Turned::Panel, bar, false, 40);
        held.begin(0);
        let mut turn = |now| held.next(now).map(|(_, _, to)| to);
        assert_eq!((turn(249), turn(250)), (None, Some(174)));
        assert_eq!((turn(299), turn(300)), (None, Some(261)));
        // The thumb, 10 px long, comes to 34 of 90 with the next page.
        assert_eq!((turn(350), turn(400)), (Some(348), None));
        assert_eq!(held.due(), None, "nothing is waited for");
        // Off the bar it waits, and goes on from there.
        for (x, y, to) in [(100, 90, None), (196, 90, Some(435)), (196, 5, None)] {
            held.hear(&Event::Move(x, y), 1000);
            assert_eq!(held.next(1050).map(|(_, _, to)| to), to);
            held.due = None;
        }
        held.hear(&Event::Up, 1100);
        held.hear(&Event::Move(196, 90), 1100);
        assert_eq!(held.due(), None);
    }

    #[test]
    fn a_press_held_on_the_rooms_bar_goes_on_up_its_messages() {
        let mut c = ChatScene::new(1280, 720, 200);
        let bar = c.scroll_bar(Scrolled::Room).unwrap();
        let track = bar.track();
        let at = |c: &ChatScene| c.scroll_bar(Scrolled::Room).unwrap().at;
        c.event(Event::Move(track.x + 4, track.y + 4), 0);
        c.event(Event::Down, 0);
        let page = track.height as i32 * 7 / 8;
        assert_eq!(at(&c), bar.at - page);
        assert!(c.next_frame().is_some_and(|due| due <= 250));
        assert!(c.tick(250));
        c.tick(300);
        assert_eq!(at(&c), bar.at - 3 * page);
        c.event(Event::Up, 310);
        c.tick(900);
        assert_eq!(at(&c), bar.at - 3 * page);
    }
}
