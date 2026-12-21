use super::*;
use stellarr_ui::icons::draw as icon;

#[derive(Default, Copy, Clone, PartialEq, Eq)]
enum Target {
    #[default]
    Search,
    Close,
    Tile(usize),
    More,
    Credit,
}
#[derive(Default)]
pub(super) struct Picker {
    thread: Option<(usize, String)>,
    pub(super) query: Draft,
    pub(super) due: Option<u64>,
    pub(super) items: Vec<Item>,
    pub(super) more: Option<u32>,
    pub(super) failed: bool,
    pub(super) loading: bool,
    pub(super) send_error: bool,
    pub(super) scroll: u32,
    focus: Target,
    pressed: Option<Target>,
    preedit: String,
}
pub(super) struct Grid {
    panel: Rect,
    input: Rect,
    close: Rect,
    area: Rect,
    credit: Rect,
    cols: usize,
    step: u32,
    tile: u32,
}
impl Grid {
    fn tile(&self, i: usize, p: &Picker) -> Rect {
        Rect::new(
            self.area.x + (i % self.cols) as i32 * (self.tile + 6) as i32,
            self.area.y + (i / self.cols) as i32 * self.step as i32 - p.scroll as i32,
            self.tile,
            self.step - 6,
        )
    }
    fn end(&self, p: &Picker) -> u32 {
        p.items.len().div_ceil(self.cols) as u32 * self.step
    }
    pub(super) fn max_scroll(&self, p: &Picker) -> u32 {
        (self.end(p) + if p.more.is_some() || p.failed { 46 } else { 6 })
            .saturating_sub(self.area.height)
    }
    fn more(&self, p: &Picker) -> Rect {
        Rect::new(
            self.area.x,
            self.area.y + self.end(p) as i32 - p.scroll as i32,
            self.area.width,
            42,
        )
    }
    pub(super) fn visible(&self, p: &Picker) -> std::ops::Range<usize> {
        let start = p.scroll / self.step;
        let end = (p.scroll + self.area.height).div_ceil(self.step);
        start as usize * self.cols..(end as usize * self.cols).min(p.items.len())
    }
    fn hit(&self, p: &Picker, (x, y): (i32, i32)) -> Option<Target> {
        if self.input.contains(x, y) {
            return Some(Target::Search);
        }
        if self.close.contains(x, y) || !self.panel.contains(x, y) {
            return Some(Target::Close);
        }
        if self.credit.contains(x, y) {
            return Some(Target::Credit);
        }
        if !self.area.contains(x, y) {
            return None;
        }
        if (p.more.is_some() || p.failed) && self.more(p).contains(x, y) {
            return Some(Target::More);
        }
        self.visible(p)
            .find(|&i| self.tile(i, p).contains(x, y))
            .map(Target::Tile)
    }
    fn reveal(&self, p: &mut Picker) {
        let r = match p.focus {
            Target::Tile(i) => self.tile(i, p),
            Target::More => self.more(p),
            _ => return,
        };
        let d = r.y - self.area.y;
        if d < 0 {
            p.scroll = p.scroll.saturating_sub(d.unsigned_abs())
        } else {
            p.scroll += (d as u32 + r.height).saturating_sub(self.area.height)
        }
    }
}
impl ChatScene {
    /// Where the open picker is drawn.
    pub(crate) fn gif_panel(&self) -> Option<Rect> {
        self.gifs.open().then(|| self.gif_grid().panel)
    }
    pub(super) fn gif_grid(&self) -> Grid {
        let g = &self.geometry;
        let small = g.w < 768;
        let panel = if small {
            Rect::new(12, 12, g.w.saturating_sub(24), g.h.saturating_sub(24))
        } else {
            let bottom = g.field.y + 5;
            let h = (bottom - 6).clamp(0, 520);
            let end = if self.panel.reading() {
                let r = self.panel_rect();
                r.x + r.width as i32 - 6
            } else {
                g.end() - 41
            };
            Rect::new((end - 468).max(0), bottom - h, 468, h as u32)
        };
        let side = if small || self.shell.coarse { 44 } else { 38 };
        let footer = if side == 44 { 44 } else { 34 };
        let input = Rect::new(
            panel.x + 12,
            panel.y + 12,
            panel.width.saturating_sub(side + 32) + u32::from(side == 38) * 2,
            side,
        );
        let close = Rect::new(input.x + input.width as i32 + 8, input.y, side, side);
        let credit = Rect::new(
            panel.x,
            panel.y + panel.height as i32 - footer as i32,
            panel.width,
            footer,
        );
        let area = Rect::new(
            input.x,
            panel.y + 51 + side as i32,
            panel.width.saturating_sub(32),
            panel.height.saturating_sub(side + 51 + footer),
        );
        let cols = if g.w < 480 { 2 } else { 3 };
        let tile = (area.width + 6)
            .checked_div(cols)
            .unwrap()
            .saturating_sub(6);
        Grid {
            panel,
            input,
            close,
            credit,
            area,
            cols: cols as usize,
            step: (tile * 3 + 2) / 4 + 6,
            tile,
        }
    }
    pub(crate) fn gif_ime(&self) -> (i32, i32) {
        let r = self.gif_grid().input;
        (r.x + 32, r.y + r.height as i32)
    }
    pub(crate) fn open_gifs(&mut self) {
        if !self.gif_offered()
            || self.gifs.sending.is_some()
            || self.live.as_ref().unwrap().pending[self.active].is_some()
        {
            return;
        }
        self.focus = Focus::default();
        self.gifs.close();
        self.gifs.picker = Some(Picker {
            thread: self.panel.reply_target(),
            due: Some(0),
            ..Default::default()
        });
    }
    fn dismiss_gifs(&mut self) {
        self.gifs.close();
        self.focus.focused = Some(Control::Gif);
        self.refresh()
    }
    pub(crate) fn gif_event(&mut self, event: &Event, now: u64) -> bool {
        if !self.gifs.open() {
            return false;
        }
        if matches!(event, Event::Key(Key::Escape) | Event::Blur) {
            self.dismiss_gifs();
            return true;
        }
        if self.gifs.sending.is_some() {
            return true;
        }
        let g = self.gif_grid();
        let b = &mut self.gifs;
        let p = b.picker.as_mut().unwrap();
        let old = p.query.body.clone();
        let mut fire = None;
        match event {
            Event::Move(x, y) => self.pointer = Some((*x, *y)),
            Event::Leave => self.pointer = None,
            Event::Scroll(d) => {
                p.scroll =
                    (i64::from(p.scroll).saturating_add(*d)).clamp(0, g.max_scroll(p) as i64) as u32
            }
            Event::Down => p.pressed = self.pointer.and_then(|xy| g.hit(p, xy)),
            Event::Up => {
                fire = p
                    .pressed
                    .take()
                    .filter(|&t| Some(t) == self.pointer.and_then(|xy| g.hit(p, xy)))
            }
            Event::Tab { reverse } => {
                let mut seq = vec![Target::Search, Target::Close];
                seq.extend((0..p.items.len()).map(Target::Tile));
                if p.more.is_some() || p.failed {
                    seq.push(Target::More)
                }
                if b.provider.as_ref().unwrap().attribution.is_some() {
                    seq.push(Target::Credit)
                }
                let i = seq.iter().position(|t| *t == p.focus).unwrap_or(0);
                p.focus = seq[(i + if *reverse { seq.len() - 1 } else { 1 }) % seq.len()];
                g.reveal(p)
            }
            Event::Text(s) => {
                p.focus = Target::Search;
                let remaining = 50usize.saturating_sub(
                    p.query.body.chars().count()
                        - p.query.body[p.query.selection()].chars().count(),
                );
                p.query.insert(
                    &s.chars()
                        .filter(|c| !c.is_control())
                        .take(remaining)
                        .collect::<String>(),
                );
                p.preedit.clear()
            }
            Event::Preedit(s) => p.preedit = s.clone(),
            Event::Key(Key::Enter | Key::Submit) => {
                fire = Some(if p.focus == Target::Search {
                    if p.failed {
                        Target::More
                    } else if p.items.is_empty() {
                        return true;
                    } else {
                        p.focus = Target::Tile(0);
                        g.reveal(p);
                        return true;
                    }
                } else {
                    p.focus
                })
            }
            Event::Key(Key::SelectAll) => {
                p.query.anchor = Some(0);
                p.query.caret = p.query.body.len();
                p.focus = Target::Search
            }
            Event::Key(k) if p.focus == Target::Search && *k != Key::Down => p.query.edit(*k),
            Event::Key(k @ (Key::Left | Key::Right | Key::Down | Key::Up))
                if !p.items.is_empty() =>
            {
                let i = if let Target::Tile(i) = p.focus {
                    i as i32
                } else {
                    -(g.cols as i32)
                };
                let n = i + match k {
                    Key::Left => -1,
                    Key::Right => 1,
                    Key::Down => g.cols as i32,
                    _ => -(g.cols as i32),
                };
                p.focus = if n < 0 {
                    Target::Search
                } else if n >= p.items.len() as i32 && (p.more.is_some() || p.failed) {
                    Target::More
                } else {
                    Target::Tile((n as usize).min(p.items.len() - 1))
                };
                g.reveal(p);
            }
            _ => {}
        }
        if p.query.body != old {
            p.items.clear();
            p.failed = false;
            p.send_error = false;
            p.loading = false;
            p.scroll = 0;
            p.more = None;
            p.pressed = None;
            p.due = Some(if p.query.body.trim().is_empty() {
                now
            } else {
                now + 280
            });
            b.cancel();
            b.visible.clear();
            return true;
        }
        match fire {
            Some(Target::Close) => self.dismiss_gifs(),
            Some(Target::Credit) => {
                if let Some(url) = b.provider.as_ref().unwrap().attribution.clone() {
                    self.dismiss_gifs();
                    self.confirm_link(url)
                }
            }
            Some(Target::Search) => {
                p.focus = Target::Search;
                if let Some((x, _)) = self.pointer {
                    let left = g.input.x + 33;
                    let shift = (width(&p.query.body[..p.query.caret], 15) + 2)
                        .saturating_sub(g.input.width.saturating_sub(41));
                    p.query.caret = caret_at(&p.query.body, 15, (x - left).max(0) as u32 + shift);
                    p.query.anchor = None;
                }
            }
            Some(Target::More) if !p.loading => {
                let r = Request::Search(
                    p.query.body.clone(),
                    language::current(),
                    p.more.unwrap_or(0),
                );
                p.loading = true;
                p.failed = false;
                p.focus = Target::Search;
                b.cancel();
                b.request(r);
            }
            Some(Target::Tile(i)) => {
                let Some(item) = p.items.get(i) else {
                    return true;
                };
                if p.thread != self.panel.reply_target()
                    || p.thread.as_ref().is_some_and(|(i, _)| *i != self.active)
                    || (self.panel.reading() && p.thread.is_none())
                {
                    return true;
                }
                let page = item.page.clone();
                if b.provider.as_ref().unwrap().id(&page) != Some(&item.id) {
                    return true;
                }
                let l = self.live.as_mut().unwrap();
                if l.pending[self.active].is_some() {
                    return true;
                }
                p.send_error = false;
                p.focus = Target::Tile(i);
                b.sending = Some(self.active);
                l.pending[self.active] = Some(page.clone());
                l.notice.clear();
                if let Some((i, id)) = &p.thread {
                    self.threads.sending_gif(*i, id.clone());
                    self.action = Some(Action::Reply(*i, id.clone(), page));
                    return true;
                }
                self.action = Some(match &self.rooms[self.active].mode {
                    Some(Mode::Reply(id, _)) => Action::Reply(self.active, id.clone(), page),
                    _ => Action::Send(self.active, page),
                });
            }
            _ => {}
        }
        true
    }
    pub(crate) fn draw_gifs(&self, s: &mut Surface) {
        let b = &self.gifs;
        let Some(p) = &b.picker else { return };
        let provider = b.provider.as_ref().unwrap();
        let g = self.gif_grid();
        let r = g.input;
        let hover = self.pointer.and_then(|xy| g.hit(p, xy));
        let active = |t| hover == Some(t) || p.focus == t;
        let center = |s: &mut Surface, r: Rect, label: &str, size: u32, color: Color| {
            s.with_clip(r, |s| {
                draw(
                    s,
                    r.x + (r.width.saturating_sub(width(label, size)) / 2) as i32,
                    r.y + (r.height as i32 - size as i32) / 2,
                    label,
                    size,
                    color,
                )
            })
        };
        let panel = g.panel;
        s.rounded(
            Rect::new(panel.x - 3, panel.y - 3, panel.width + 6, panel.height + 8),
            16,
            Color::rgba(0, 0, 0, 54),
        );
        s.rounded(panel, 14, PANEL);
        s.rounded(r, 6, OVER);
        s.border(
            r,
            6,
            1,
            if p.focus == Target::Search {
                rgb(83, 83, 90)
            } else {
                LINE
            },
        );
        icon(
            s,
            "search",
            r.x + 10,
            r.y + r.height as i32 / 2 - 8,
            16,
            DIM,
        );
        if active(Target::Close) {
            s.rounded(g.close, 6, OVER)
        }
        center(s, g.close, "×", 18, BODY);
        let input = Rect::new(r.x + 33, r.y, r.width.saturating_sub(41), r.height);
        s.with_clip(input, |s| {
            let y = input.y + input.height as i32 / 2 - 9;
            if p.query.body.is_empty() && p.preedit.is_empty() {
                draw(
                    s,
                    input.x,
                    y,
                    &format!(
                        "{} {}",
                        tr!("Szukaj w serwisie", "Search", "Suche auf"),
                        provider.name
                    ),
                    15,
                    DIM,
                )
            } else {
                let before = &p.query.body[..p.query.caret];
                let after = &p.query.body[p.query.caret..];
                let caret = width(before, 15);
                let x = input.x - (caret + 2).saturating_sub(input.width) as i32;
                if p.query.anchor.is_some() {
                    let sel = p.query.selection();
                    s.fill(
                        Rect::new(
                            x + width(&p.query.body[..sel.start], 15) as i32,
                            y,
                            width(&p.query.body[sel], 15),
                            18,
                        ),
                        BRAND,
                    )
                }
                draw(s, x, y, &format!("{before}{}{after}", p.preedit), 15, INK);
                if p.focus == Target::Search {
                    s.fill(Rect::new(x + caret as i32, y, 1, 18), INK)
                }
            }
        });
        let title = if b.sending.is_some() {
            tr!("Wysyłanie…", "Sending…", "Wird gesendet…")
        } else if p.send_error {
            tr!("Błąd wysyłania", "Send failed", "Senden fehlgeschlagen")
        } else if p.query.body.trim().is_empty() {
            tr!("Popularne", "Trending", "Beliebt")
        } else {
            tr!("Wyniki", "Results", "Ergebnisse")
        };
        draw(
            s,
            r.x,
            g.area.y - 25,
            title,
            12,
            if p.send_error { RED } else { BODY },
        );
        if g.cols == 3 {
            let hint = tr!(
                "Wybór wysyła od razu",
                "Selection sends immediately",
                "Auswahl wird sofort gesendet"
            );
            draw(
                s,
                g.area.x + g.area.width as i32 - width(hint, 12) as i32,
                g.area.y - 25,
                hint,
                12,
                DIM,
            );
        }
        s.with_clip(g.area, |s| {
            if p.items.is_empty() && !p.failed {
                if p.loading || p.due.is_some() {
                    for i in 0..12 {
                        s.rounded(g.tile(i, p), 7, OVER)
                    }
                } else {
                    center(
                        s,
                        g.area,
                        tr!("Brak wyników", "No GIFs found", "Keine GIFs gefunden"),
                        14,
                        DIM,
                    )
                }
            }
            for i in g.visible(p) {
                let r = g.tile(i, p);
                let item = &p.items[i];
                s.rounded(r, 7, OVER);
                if let Some(c) = b.visible.get(&item.id) {
                    if c.picture.is_some() {
                        c.draw(s, r, true)
                    } else {
                        center(s, r, &item.alt, 12, BODY)
                    }
                }
                if !item.creator.is_empty() {
                    let footer = Rect::new(r.x, r.y + r.height as i32 - 20, r.width, 20);
                    s.fill(footer, Color::rgba(0, 0, 0, 130));
                    center(s, footer, &format!("@{}", item.creator), 11, WHITE)
                }
                // The native bitmap primitive clips to a rectangle. Mask
                // the outer pixels for a six-pixel corner in both renderers.
                if r.width >= 12 && r.height >= 12 {
                    for (dy, w) in [(0, 4), (1, 2), (2, 1), (3, 1)] {
                        for y in [r.y + dy, r.y + r.height as i32 - 1 - dy] {
                            s.fill(Rect::new(r.x, y, w, 1), PANEL);
                            s.fill(Rect::new(r.x + (r.width - w) as i32, y, w, 1), PANEL);
                        }
                    }
                }
                if active(Target::Tile(i)) {
                    s.border(r, 5, 2, LILAC)
                }
            }
            if p.failed || p.more.is_some() {
                let more = g.more(p);
                s.rounded(more, 7, if active(Target::More) { BRAND } else { OVER });
                center(
                    s,
                    more,
                    if p.loading {
                        tr!("Wczytywanie…", "Loading…", "Wird geladen…")
                    } else if p.failed {
                        tr!(
                            "Błąd · Ponów",
                            "Failed · Retry",
                            "Fehler · Erneut versuchen"
                        )
                    } else {
                        tr!("Pokaż więcej", "Show more", "Mehr anzeigen")
                    },
                    13,
                    INK,
                );
            }
        });
        let max = g.max_scroll(p);
        if max > 0 {
            let h = g.area.height.min(48);
            let offset =
                u64::from(g.area.height - h) * u64::from(p.scroll.min(max)) / u64::from(max);
            s.fill(
                Rect::new(
                    panel.x + panel.width as i32 - 5,
                    g.area.y + offset as i32,
                    3,
                    h,
                ),
                LINE,
            )
        }
        s.fill(Rect::new(panel.x, g.credit.y, panel.width, 1), LINE);
        if provider.template.is_none() {
            let r = Rect::new(
                panel.x + panel.width as i32 - 112,
                g.credit.y + (g.credit.height as i32 - 21) / 2,
                100,
                21,
            );
            s.bitmap(r, 200, 42, stellarr_client::gifs::mark(), false);
            if active(Target::Credit) {
                s.border(g.credit, 6, 1, LILAC)
            }
            return;
        }
        let credit = &provider.credit;
        let x = (panel.x + panel.width as i32 - 12 - width(credit, 12) as i32).max(panel.x + 10);
        s.with_clip(g.credit, |s| {
            draw(
                s,
                x,
                g.credit.y + g.credit.height as i32 / 2 - 7,
                credit,
                12,
                if active(Target::Credit) { LILAC } else { DIM },
            )
        });
    }
}

#[test]
fn click_targets_page_and_motion_lifecycle() {
    for w in [320, 680, 1280] {
        let mut c =
            ChatScene::connected(w, 700, "Room".into(), "Me".into(), vec!["channel".into()]);
        let (provider, page) = stellarr_client::gifs::fixture();
        c.gifs.provider = Some(provider);
        c.gifs.enabled = true;
        c.relayout();
        let controls = c.controls();
        let rect = |t| controls.iter().find(|(k, _)| *k == t).unwrap().1;
        let click = |c: &mut ChatScene, r: Rect| {
            c.event(Event::Move(r.x + 10, r.y + 10), 0);
            c.event(Event::Down, 0);
            c.event(Event::Up, 0);
        };
        if w < 768 {
            // The touch row keeps emoji and the microphone; GIFs open from
            // the plus sheet, after formatting and code.
            assert!(!controls.iter().any(|(k, _)| *k == Control::Gif));
            click(&mut c, rect(Control::Attach));
            for key in [Key::Down, Key::Down, Key::Enter] {
                c.event(Event::Key(key), 0);
            }
        } else {
            let gif = rect(Control::Gif);
            assert!(gif.x < rect(Control::Emoji).x);
            click(&mut c, gif);
        }
        assert!(c.gifs.open());
        c.tick_gifs(0);
        c.gif_update(Update::Results(c.gifs.serial, Some(page)));
        c.tick_gifs(1);
        let picture = Picture {
            frames: (0..2)
                .map(|_| stellarr_client::images::Frame {
                    width: 1,
                    height: 1,
                    rgba: vec![255; 4],
                    delay_ms: 100,
                })
                .collect(),
            poster_only: false,
        };
        c.gif_update(Update::Media(c.gifs.serial, Some(picture)));
        c.tick_gifs(2);
        assert_eq!(c.gifs.deadline(), Some(102));
        c.set_reduced_motion(true);
        assert!(c.gifs.deadline().is_none() && c.gifs.visible.is_empty());
        let grid = c.gif_grid();
        let p = c.gifs.picker.as_mut().unwrap();
        p.more = Some(24);
        p.scroll = grid.max_scroll(p);
        let visible = grid.visible(p);
        for i in visible {
            c.gifs
                .visible
                .insert(p.items[i].id.clone(), Clip::default());
        }
        c.tick_gifs(3);
        assert!(c.gifs.picker.as_ref().unwrap().loading);
        c.gif_update(Update::Results(c.gifs.serial, None));
        let p = c.gifs.picker.as_ref().unwrap();
        assert!(p.failed && p.items.len() == 24);
        let more = grid.more(p);
        click(&mut c, more);
        assert!(c.gifs.picker.as_ref().unwrap().loading);
        c.gif_update(Update::Results(
            c.gifs.serial,
            Some(stellarr_client::gifs::fixture().1),
        ));
        c.event(Event::Scroll(-10000), 0);
        let tile = grid.tile(1, c.gifs.picker.as_ref().unwrap());
        click(&mut c, tile);
        assert_eq!(
            c.take_action(),
            Some(Action::Send(0, "https://orbit.example/g/star-1".into()))
        );
    }
}

#[test]
fn thread_gif_is_a_reply_and_preserves_both_drafts() {
    use stellarr_client::{chat_ops::ResultView, gifs::Update};
    let mut c = ChatScene::connected(1440, 800, "Room".into(), "Me".into(), vec!["one".into()]);
    let (provider, page) = stellarr_client::gifs::fixture();
    c.gifs.provider = Some(provider);
    c.gifs.enabled = true;
    c.rooms[0].draft.insert("channel");
    c.open_thread(0, "root".into(), false);
    let Some(Action::Lookup(0, token, _)) = c.take_action() else {
        panic!()
    };
    c.lookup_result(
        0,
        token,
        ResultView::Thread(
            "root".into(),
            vec![stellarr_client::Message {
                id: "root".into(),
                content: "topic".into(),
                ..Default::default()
            }],
        ),
    );
    c.event(Event::Text("private".into()), 0);
    c.open_gifs();
    c.tick_gifs(0);
    c.gif_update(Update::Results(c.gifs.serial, Some(page)));
    let grid = c.gif_grid();
    let tile = grid.tile(1, c.gifs.picker.as_ref().unwrap());
    for e in [
        Event::Move(tile.x + 10, tile.y + 10),
        Event::Down,
        Event::Up,
    ] {
        c.event(e, 0);
    }
    assert_eq!(
        c.take_action(),
        Some(Action::Reply(
            0,
            "root".into(),
            "https://orbit.example/g/star-1".into()
        ))
    );
    c.finish_send(0, None);
    assert_eq!(c.thread_caption(), "private");
    assert_eq!(c.room().draft.body, "channel");
    assert!(!c.gifs.open())
}
