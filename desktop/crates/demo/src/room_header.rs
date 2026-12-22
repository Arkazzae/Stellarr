//! The bar above a channel's transcript, laid out as the web RoomHeader.
//! It is painted on every frame, so it measures only the title and topic and
//! allocates nothing.
use super::*;
use Control::*;
use appearance::rows::{px, snap};
use shell::mix;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::FAST;
use stellarr_ui::text::{Face, LineBox, draw_weighted, weighted_width};

/// Draws one line, cut with an ellipsis where it would cross `end`.
pub(super) fn elide(
    s: &mut Surface,
    x: i32,
    y: impl Into<LineBox>,
    end: i32,
    text: &str,
    size: u32,
    color: Color,
) {
    elide_face(s, (x, y, end), text, Face::regular(size), color)
}
/// One line in any of the web's faces, cut as `elide` cuts.
pub(super) fn elide_face(
    s: &mut Surface,
    (x, y, end): (i32, impl Into<LineBox>, i32),
    text: &str,
    face: Face,
    color: Color,
) {
    let y = y.into();
    let room = (end - x).max(0) as u32;
    if face.width(text) <= room {
        return face.draw(s, x, y, text, color);
    }
    if room < face.width("…") {
        return;
    }
    let head = &text[..face.cut(text, i64::from(room) << 6)];
    face.draw(s, x, y, head, color);
    let at = (i64::from(x) << 6) + face.run_advance(head) as i64;
    face.draw_run(s, at, y, "…", color);
}

/// The bell's count, as the web badge writes it.
fn badge(count: u64, buf: &mut [u8; 3]) -> &str {
    if count > 99 {
        return "99+";
    }
    let n = count as u8;
    let len = if n >= 10 {
        buf[0] = b'0' + n / 10;
        buf[1] = b'0' + n % 10;
        2
    } else {
        buf[0] = b'0' + n;
        1
    };
    std::str::from_utf8(&buf[..len]).unwrap_or_default()
}

impl ChatScene {
    /// Round buttons are 34 px, or 44 px for touch, as `.room-header .pill-btn`.
    fn pill_size(&self) -> u32 {
        if self.shell.coarse { 44 } else { 34 }
    }
    pub(super) fn older_pending(&self) -> bool {
        self.live.as_ref().is_some_and(|l| l.reading.loading())
    }
    pub(super) fn panel_pressed(&self) -> bool {
        self.panel.open && !self.panel.reading()
    }
    /// The burger below 768 px, then from the right: people below 1024 px,
    /// the channel panel, the inbox bell and the history pager.
    pub(super) fn header_controls(&self, list: &mut Vec<(Control, Rect)>) {
        if self.header_gone() {
            return;
        }
        let v = self.geometry.viewport;
        let compact = v.x == 0;
        if compact {
            let b = if self.shell.coarse { 44 } else { 32 };
            list.push((Menu, Rect::new(12, (TOP - b as i32) / 2, b, b)));
        }
        let side = self.pill_size();
        // `.pill-bar` keeps its edge here, a clear pixel round the buttons.
        let mut right = self.header_end() - if compact { 13 } else { 21 };
        let mut tool = |c, w: u32, h: u32| {
            right -= w as i32;
            list.push((c, Rect::new(right, (TOP - h as i32) / 2, w, h)));
            right -= 4;
        };
        if self.geometry.w < 1024 {
            tool(Roster, side, side);
        }
        if self.live.is_some() {
            // The call's view puts the panel aside, and its button with it.
            if !self.no_text() && !self.room_in_call() {
                tool(History, side, side);
            }
            tool(Notifications, side, side);
        }
    }
    /// `.pill-btn`: the overlay and the ink fade in over 90 ms, under the
    /// pointer and while pressed, and keyboard focus draws the page's
    /// outline two pixels out.
    fn pill(&self, s: &mut Surface, c: Control, r: Rect, name: &str, size: u32, pressed: bool) {
        let hover = self.rail_hover(c);
        let radius = if c == Menu { 6 } else { r.width / 2 };
        let on = if pressed { 1f32 } else { 0. };
        let on = s.ease("header.pressed", std::mem::discriminant(&c), on, FAST);
        let on = (on * 255.).round() as u8;
        self.rail_wash(s, r, radius, OVER, hover.max(on));
        // An open inbox has the keyboard, and gives it back to its bell.
        if c != Notifications || !self.inbox_open() {
            self.rail_focus_in(s, c, r, radius);
        }
        let accent = self.rail_tone(LILAC);
        let color = match on {
            _ if c == Roster => accent,
            0 => self.rail_lit(BODY, INK, hover),
            255 => accent,
            _ => mix(self.rail_lit(BODY, INK, hover), accent, on),
        };
        // The bell's 17 px stand half a pixel in, which rounds up. In Friends
        // the button's own place is a fraction, short of a whole one by the
        // words on the button after it.
        let rest = if c == Notifications {
            self.dm_bell_rest()
        } else {
            0
        };
        let x = snap(px(r.x) + rest + px((r.width - size) as i32) / 2);
        // The toolbar's middle is half a pixel over a whole one, but not that
        // of a phone's first row in Friends.
        let low = u32::from(self.friends_shown() && r.height == 44);
        let y = r.y + (r.height - size + low) as i32 / 2;
        icon(s, name, x, y, size, color);
    }
    /// The inbox's bell and the count on its shoulder, on the header of
    /// either side.
    pub(super) fn paint_bell(&self, s: &mut Surface, r: Rect) {
        self.pill(s, Notifications, r, "bell", 17, false);
        if self.inbox_unread == 0 {
            return;
        }
        // `.notification-badge`: 10 px at 700, inside a 2 px edge of the
        // room's ground.
        let mut buf = [0; 3];
        let text = badge(self.inbox_unread, &mut buf);
        let wide = weighted_width(text, 10, 700);
        let w = (wide + 12).max(16);
        let (x, y) = (r.x + r.width as i32 + 4 - w as i32, r.y - 2);
        s.rounded(Rect::new(x, y, w, 16), 8, ROOM);
        s.rounded(Rect::new(x + 2, y + 2, w - 4, 12), 6, BRAND);
        let at = x + (w - wide) as i32 / 2;
        let y = LineBox::centred_in(10, 1000, y, 16);
        draw_weighted(s, at, y, text, 10, 700, ON_BRAND);
    }
    /// Where the bell stands on the header on screen.
    pub(super) fn bell_place(&self) -> Option<Rect> {
        if self.social.open {
            return self.dm_bell_place();
        }
        let mut list = vec![];
        self.header_controls(&mut list);
        let bell = list.into_iter().find(|(c, _)| *c == Notifications);
        bell.map(|(_, r)| r)
    }
    /// The call's channel and its topic, while the call has the room.
    fn call_title(&self) -> Option<(&str, &str)> {
        let v = self.voice.as_ref().filter(|_| self.room_in_call())?;
        let i = v.place()?;
        let topic = self.rail_topic(Voice(i)).unwrap_or_default();
        Some((&v.rooms[i].name, topic))
    }
    /// The glyph, the name and the topic over the room.
    pub(super) fn room_title(&self) -> (&'static str, &str, &str) {
        if let Some((name, topic)) = self.call_title() {
            ("speaker", name, topic)
        } else if self.no_text() {
            ("server", web!("srv.audit.kind.server"), "")
        } else {
            let topic = self.shell.channels.get(self.active);
            let topic = topic.map_or("", |(topic, _)| topic.as_str());
            ("hash", self.channel(self.active), topic)
        }
    }
    pub(super) fn paint_header(&self, s: &mut Surface, list: &[(Control, Rect)]) {
        if self.header_gone() {
            return;
        }
        let g = &self.geometry;
        let v = g.viewport;
        let compact = v.x == 0;
        let gap = if compact { 8 } else { 12 };
        let mut left = v.x + 20;
        let mut tools = self.header_end() - if compact { 12 } else { 20 };
        for &(c, r) in list {
            if r.y >= TOP {
                continue;
            }
            match c {
                Menu => {
                    left = r.x + r.width as i32 + 8;
                    self.pill(s, c, r, "list", 18, false);
                    continue;
                }
                History => self.pill(s, c, r, "channelPanel", 16, self.panel_pressed()),
                Roster => self.pill(s, c, r, "users", 16, self.overlay()),
                Notifications => self.paint_bell(s, r),
                _ => continue,
            }
            tools = tools.min(r.x - 1);
        }
        let (glyph, name, topic) = self.room_title();
        icon(s, glyph, left, 17, 18, DIM);
        // `.room-header h2`: 16 px at 550.
        let title = left + 18 + gap;
        let limit = tools - gap;
        let y = LineBox::in_head(16, 2240, 0, TOP as u32);
        elide_face(s, (title, y, limit), name, Face::new(16, 550), INK);
        let start = title + weighted_width(name, 16, 550) as i32 + 12;
        if !compact && limit - start > 36 && !topic.is_empty() {
            let rule = self.appearance.tones.line_subtle;
            s.border_start(Rect::new(start, 16, 1, 20), rule);
            let y = LineBox::in_head(13, 2080, 0, TOP as u32);
            elide(s, start + 13, y, limit, topic, 13, DIM);
        }
        s.border_end(
            Rect::new(v.x, 51, (self.header_end() - v.x) as u32, 1),
            LINE,
        );
    }
}

/// Writes a binary PPM named `name` to `STELLARR_PREVIEW_DIR`.
#[cfg(test)]
pub(super) fn preview(s: &Surface, name: &str) {
    use std::io::Write;
    let dir = std::path::PathBuf::from(std::env::var_os("STELLARR_PREVIEW_DIR").unwrap());
    let (w, h) = (s.width(), s.height());
    let mut out =
        std::io::BufWriter::new(std::fs::File::create(dir.join(format!("{name}.ppm"))).unwrap());
    write!(out, "P6\n{w} {h}\n255\n").unwrap();
    for p in s.pixels().as_chunks::<4>().0 {
        out.write_all(&p[..3]).unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene(w: u32, h: u32) -> ChatScene {
        let mut c = ChatScene::connected(
            w,
            h,
            "Klub Nocny".into(),
            "Ja".into(),
            vec!["ogólny-i-bardzo-długa-nazwa-kanału".into(), "wypady".into()],
        );
        c.shell.channels = vec![
            (
                "Sprawy klubowe, spotkania i wszystko, co trzeba wiedzieć przed wyjazdem".into(),
                String::new(),
            ),
            (String::new(), String::new()),
        ];
        c.inbox_unread = 120;
        c.live.as_mut().unwrap().older = true;
        c.relayout();
        c
    }
    fn header(c: &ChatScene) -> Vec<(Control, Rect)> {
        let mut list: Vec<_> = c
            .controls()
            .into_iter()
            .filter(|(_, r)| r.y < TOP && r.x >= c.geometry.viewport.x && r.x < c.header_end())
            .filter(|(c, _)| matches!(c, Menu | Roster | History | Notifications | Older))
            .collect();
        list.sort_by_key(|(_, r)| r.x);
        list
    }

    #[test]
    fn toolbar_follows_the_web_order_and_breakpoints() {
        for (w, burger, people) in [
            (320, true, true),
            (680, true, true),
            (980, false, true),
            (1280, false, false),
            (1440, false, false),
        ] {
            let c = scene(w, 800);
            let list = header(&c);
            let names: Vec<_> = list.iter().map(|(c, _)| *c).collect();
            let mut expected = vec![];
            if burger {
                expected.push(Menu);
            }
            expected.extend([Notifications, History]);
            if people {
                expected.push(Roster);
            }
            assert_eq!(names, expected, "{w}");
            let pills: Vec<_> = list.iter().filter(|(c, _)| *c != Menu).collect();
            for pair in pills.windows(2) {
                assert_eq!(pair[0].1.x + 34 + 4, pair[1].1.x, "{w}");
            }
            let last = pills.last().unwrap().1;
            let pad = if w < 768 { 13 } else { 21 };
            assert_eq!(last.x + last.width as i32 + pad, c.header_end(), "{w}");
            assert!(pills.iter().all(|(_, r)| r.width == 34 && r.y == 9));
            if burger {
                assert_eq!(list[0].1, Rect::new(12, 10, 32, 32));
            }
        }
    }

    #[test]
    fn no_search_button_and_touch_targets_grow() {
        let mut demo = ChatScene::new(1280, 800, 4);
        assert!(!demo.controls().iter().any(|(c, _)| *c == Search));
        demo.event(Event::Key(Key::Find), 0);
        assert!(demo.shell.search, "Ctrl+F keeps the local find");
        // It leaves the keyboard where it was, as a browser's own does.
        demo.event(Event::Key(Key::Escape), 0);
        assert!(!demo.shell.search && demo.focus.focused.is_none());
        demo.focus.focused = Some(Input);
        demo.event(Event::Key(Key::Find), 0);
        assert_eq!(demo.focus.focused, Some(Query));
        demo.event(Event::Key(Key::Escape), 0);
        assert_eq!(demo.focus.focused, Some(Input));
        let mut c = scene(680, 700);
        c.pointer_coarse(true);
        let list = header(&c);
        assert!(
            list.iter()
                .all(|(_, r)| r.width == 44 && r.height == 44 && r.y == 4)
        );
    }

    #[test]
    fn panel_and_roster_buttons_report_their_state() {
        let mut c = scene(1280, 800);
        assert!(!c.panel_pressed());
        c.activate(History);
        assert!(c.panel_pressed());
        c.activate(History);
        assert!(!c.panel_pressed());
        let mut n = scene(680, 700);
        n.activate(Roster);
        assert!(n.overlay());
    }

    #[test]
    fn older_button_asks_for_one_page_and_waits_for_it() {
        let mut c = scene(1280, 800);
        c.live.as_mut().unwrap().older = true;
        // The button lives over the transcript, as the web's `.tr-older`.
        assert!(!header(&c).iter().any(|(k, _)| *k == Older));
        assert!(!c.older_pending());
        c.activate(Older);
        assert!(c.older_pending());
        let Some(Action::Lookup(0, token, None)) = c.take_action() else {
            panic!()
        };
        // A second press while the page is on its way asks for nothing.
        c.activate(Older);
        assert!(c.take_action().is_none());
        c.lookup_result(0, token, stellarr_client::chat_ops::ResultView::Done);
        assert!(!c.older_pending());
    }

    #[test]
    fn badge_and_elision_match_the_web_limits() {
        let mut buf = [0; 3];
        assert_eq!(badge(7, &mut buf), "7");
        assert_eq!(badge(42, &mut buf), "42");
        assert_eq!(badge(99, &mut buf), "99");
        assert_eq!(badge(100, &mut buf), "99+");
        let text = "Sprawy klubowe i spotkania";
        let mut s = Surface::new(200, 30);
        for end in [0, 8, 40, 90, 400] {
            elide(&mut s, 0, 0, end, text, 13, INK);
        }
        let mut wide = Surface::new(400, 30);
        let mut cut = Surface::new(400, 30);
        elide(&mut wide, 0, 0, 400, text, 13, INK);
        draw(&mut cut, 0, 0, text, 13, INK);
        assert_eq!(wide.pixels(), cut.pixels());
        let mut narrow = Surface::new(400, 30);
        elide(&mut narrow, 0, 0, 90, text, 13, INK);
        let lit = |s: &Surface, from: usize| {
            s.pixels()
                .as_chunks::<4>()
                .0
                .iter()
                .enumerate()
                .any(|(i, p)| i % 400 >= from && p[3] > 0)
        };
        assert!(lit(&narrow, 60) && !lit(&narrow, 91));
    }

    #[test]
    fn the_title_is_drawn_and_cut_in_its_own_weight() {
        let text = "ogólny-i-bardzo-długa-nazwa-kanału";
        let mut whole = Surface::new(400, 30);
        let mut weighted = Surface::new(400, 30);
        let mut plain = Surface::new(400, 30);
        elide_face(&mut whole, (0, 0, 400), text, Face::new(16, 550), INK);
        draw_weighted(&mut weighted, 0, 0, text, 16, 550, INK);
        draw(&mut plain, 0, 0, text, 16, INK);
        assert_eq!(whole.pixels(), weighted.pixels());
        assert_ne!(whole.pixels(), plain.pixels());
        let mut narrow = Surface::new(400, 30);
        elide_face(&mut narrow, (0, 0, 120), text, Face::new(16, 550), INK);
        let lit = |s: &Surface, from: usize| {
            s.pixels()
                .as_chunks::<4>()
                .0
                .iter()
                .enumerate()
                .any(|(i, p)| i % 400 >= from && p[3] > 0)
        };
        assert!(lit(&narrow, 90) && !lit(&narrow, 121));
    }

    #[test]
    fn title_and_topic_stop_before_the_toolbar() {
        for w in [320, 680, 1280, 1440] {
            let c = scene(w, 800);
            let mut s = Surface::new(w, 800);
            c.draw(&mut s);
            let tools = header(&c)
                .iter()
                .filter(|(c, _)| *c != Menu)
                .map(|(_, r)| r.x)
                .min()
                .unwrap();
            // Nothing is painted in the gap between the text and the first tool.
            let px = s.pixels().as_chunks::<4>().0;
            let at = |x: i32, y: i32| px[(y * w as i32 + x) as usize];
            let row = |y: i32| (tools - 7..tools).all(|x| at(x, y) == at(tools - 1, y));
            assert!((18..34).all(row), "{w}");
        }
    }

    #[test]
    #[ignore = "writes header previews to STELLARR_PREVIEW_DIR"]
    fn preview_header() {
        for (w, h) in [(320, 700), (680, 680), (1280, 800), (1440, 900)] {
            let mut c = scene(w, h);
            c.rooms[0].messages = fixture::messages(1, 10);
            let heights = c.rooms[0]
                .messages
                .iter()
                .map(|r| r.height(c.geometry.column(), c.appearance.style))
                .collect::<Vec<_>>();
            c.rooms[0].timeline.refill(&heights);
            let mut s = Surface::new(w, h);
            c.draw(&mut s);
            preview(&s, &format!("header-{w}"));
        }
    }

    #[test]
    #[ignore = "prints header painting cost; run with --ignored --nocapture"]
    fn header_paint_cost() {
        for (w, h) in [(320, 700), (680, 680), (1280, 800), (1440, 900)] {
            let c = scene(w, h);
            let list = c.controls();
            let mut s = Surface::new(w, h);
            let mut run = |n: u32| {
                let t = std::time::Instant::now();
                for _ in 0..n {
                    s.with_palette(c.appearance.colors, |s| c.paint_header(s, &list));
                }
                t.elapsed().as_nanos() as u64 / u64::from(n)
            };
            for _ in 0..20 {
                run(50);
            }
            let mut samples: Vec<u64> = (0..201).map(|_| run(50)).collect();
            samples.sort_unstable();
            let at = |p: usize| samples[(samples.len() * p).div_ceil(100) - 1];
            println!(
                "header {w}x{h}: p50 {} ns, p95 {} ns, p99 {} ns",
                at(50),
                at(95),
                at(99)
            );
        }
    }
}
