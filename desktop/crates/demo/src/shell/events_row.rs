//! The row over the rail's channels: how many of the server's events are
//! coming, or that one runs now. It opens their list beside the rail.
use super::*;
use crate::chat_ops::coming_events;
use stellarr_client::chat_ops::agenda::{Meeting, clock::Timestamp};
use stellarr_ui::icons::draw as icon;
use stellarr_ui::text::{Face, LineBox};
use view::label_face;

#[derive(Default)]
pub(crate) struct EventsRow {
    meetings: Vec<Meeting>,
    upcoming: usize,
    live: bool,
    /// When one of them starts or ends next, on the scene's clock.
    due: Option<u64>,
    stale: bool,
}
impl EventsRow {
    pub(crate) fn due(&self) -> Option<u64> {
        self.due
    }
}
impl ChatScene {
    /// The server's events as they are now.
    pub(crate) fn rail_events(&mut self, meetings: &[Meeting]) {
        self.shell.events.meetings = meetings.to_vec();
        self.shell.events.stale = true;
        self.count_events(Timestamp::now());
        self.clamp_rail_scroll();
        self.refresh();
    }
    fn count_events(&mut self, now: Timestamp) -> Option<Timestamp> {
        let row = &mut self.shell.events;
        let next;
        (row.upcoming, row.live, next) = coming_events(&row.meetings, now);
        next
    }
    /// Counts again once an event starts or ends, and at no other time.
    pub(crate) fn events_tick(&mut self, now_ms: u64) {
        let row = &mut self.shell.events;
        if !std::mem::take(&mut row.stale) && row.due.is_none_or(|due| now_ms < due) {
            return;
        }
        let now = Timestamp::now();
        let next = self.count_events(now);
        self.shell.events.due = next.map(|at| {
            let wait = at.as_millisecond() - now.as_millisecond();
            now_ms + wait.max(0) as u64 + 1
        });
    }
    /// Nothing to show and nothing to create: no row at all.
    fn events_shown(&self) -> bool {
        !self.shell.events.meetings.is_empty() || self.suggestions.allowed("createEvents")
    }
    /// How much of the rail the row takes, and the row itself at `r`.
    pub(super) fn events_row(&self, r: Rect, visit: &mut impl FnMut(Control, Rect)) -> i32 {
        if !self.events_shown() {
            return 0;
        }
        visit(Events, r);
        // The row and the space under it.
        self.rail_sizes().row as i32 + 4
    }
    /// Opens the list past the rail's edge, level with the row.
    pub(super) fn press_events_row(&mut self) {
        let mut top = 0;
        self.nav(|c, r| {
            if c == Events {
                top = r.y
            }
        });
        let rail = self.geometry.rail;
        self.open_events(Some((rail.x + rail.width as i32 + 8, top)));
    }
    /// The count as it is read out; none while an event runs.
    pub(crate) fn events_words(&self) -> Option<String> {
        let row = &self.shell.events;
        if row.live {
            return Some(web!("event.railLive").into());
        }
        let count = row.upcoming;
        (count > 0).then(|| {
            tr_fmt!(
                "Nadchodzące: {count}",
                "Upcoming: {count}",
                "Anstehend: {count}"
            )
        })
    }
    pub(crate) fn paint_events_row(&self, s: &mut Surface, r: Rect) {
        self.rail_wash(s, r, 6, OVER, self.rail_row(Events));
        let row = &self.shell.events;
        let mark = if row.live { MINT } else { BODY };
        icon(
            s,
            "calendar",
            r.x + 9,
            r.y + (r.height as i32 - 14) / 2,
            14,
            mark,
        );
        let mut end = r.x + r.width as i32 - 8;
        if row.live {
            // `.now`: 12 px at 550.
            let face = Face::new(12, 550);
            let words = web!("event.railLive");
            end -= face.width(words) as i32;
            let y = LineBox::centred(12, r.y, r.height);
            face.draw(s, end, y, words, MINT);
            end -= 8;
        } else if row.upcoming > 0 {
            // `.count`: 11.5 px at 600 in a pill of at least 20 px.
            let face = Face::new(11, 600).and_a_half();
            let words = row.upcoming.to_string();
            let w = (face.width(&words) + 12).max(20);
            end -= w as i32;
            let pill = Rect::new(end, r.y + (r.height as i32 - 18) / 2, w, 18);
            s.rounded(pill, 9, OVER);
            let x = end + (w - face.width(&words)) as i32 / 2;
            let y = face.line_in(1840, pill.y, pill.height);
            face.draw(s, x, y, &words, BODY);
            end -= 8;
        }
        let face = Face::regular(13);
        let y = LineBox::centred(13, r.y, r.height);
        label_face(s, r.x + 32, y, end, web!("event.rail"), face, INK);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat_ops::meeting;

    fn scene() -> ChatScene {
        let mut s = ChatScene::connected(
            1280,
            800,
            "Klub".into(),
            "Ada".into(),
            vec!["ogólny".into()],
        );
        s.channels(vec![(String::new(), String::new())]);
        let room = stellarr_client::chat_ops::admin::Room {
            section_id: None,
            id: "one".into(),
            name: "ogólny".into(),
            topic: String::new(),
            user_limit: 0,
            kind: "text".into(),
        };
        let layout = stellarr_client::chat_ops::admin::order::Layout {
            rooms: vec![room],
            sections: vec![],
        };
        s.navigation(std::sync::Arc::new(layout), &["one".into()]);
        s
    }
    fn row(s: &ChatScene) -> Option<Rect> {
        let list = s.controls();
        list.into_iter().find(|(c, _)| *c == Events).map(|(_, r)| r)
    }
    fn first(s: &ChatScene) -> i32 {
        let list = s.controls();
        list.into_iter()
            .find(|(c, _)| *c == Group(0))
            .map(|(_, r)| r.y)
            .unwrap()
    }

    #[test]
    fn the_row_stands_over_the_channels_for_whoever_has_a_use_for_it() {
        let mut s = scene();
        assert!(row(&s).is_none());
        let without = first(&s);
        s.composer_permissions(vec!["createEvents".into()]);
        assert_eq!(row(&s).map(|r| r.y), Some(without));
        assert_eq!(first(&s), without + 36);
        assert!(s.events_words().is_none());
        s.composer_permissions(vec![]);
        assert!(row(&s).is_none());
        s.rail_events(&[meeting("a", "2126-01-01T10:00:00Z", None)]);
        assert!(row(&s).is_some());
        assert_eq!(s.events_words().as_deref(), Some("Nadchodzące: 1"));

        // Its press asks for the list, which stands past the rail.
        s.activate(Events);
        assert!(s.tools.is_open() && s.take_action().is_some());
        // The list has the pointer from then on, so the row goes out.
        s.focus.hovered = Some(Events);
        s.event(Event::Move(900, 700), 0);
        assert!(s.focus.hovered.is_none());
    }

    #[test]
    fn it_counts_again_when_an_event_starts_or_ends_and_not_before() {
        let mut s = scene();
        let at = |s: &str| s.parse::<Timestamp>().unwrap();
        s.rail_events(&[
            meeting("a", "2030-01-01T10:00:00Z", Some("2030-01-01T11:00:00Z")),
            meeting("b", "2030-01-02T10:00:00Z", None),
        ]);
        let says = |s: &ChatScene| (s.shell.events.upcoming, s.shell.events.live);
        for (now, want, next) in [
            (
                "2029-12-31T10:00:00Z",
                (2, false),
                Some("2030-01-01T10:00:00Z"),
            ),
            (
                "2030-01-01T10:00:00Z",
                (1, true),
                Some("2030-01-01T11:00:00Z"),
            ),
            (
                "2030-01-01T11:00:00Z",
                (1, false),
                Some("2030-01-02T10:00:00Z"),
            ),
            ("2030-01-02T10:00:00Z", (0, true), None),
        ] {
            assert_eq!(s.count_events(at(now)), next.map(at), "{now}");
            assert_eq!(says(&s), want, "{now}");
        }
        // The window is asked for one frame, when that is due.
        s.rail_events(&[meeting("a", "2126-01-01T10:00:00Z", None)]);
        s.tick(1_000);
        let due = s.shell.events.due().unwrap();
        assert!(due > 1_000 && s.next_frame().is_some_and(|at| at <= due));
        s.rail_events(&[]);
        s.tick(2_000);
        assert!(s.shell.events.due().is_none());
    }
}
