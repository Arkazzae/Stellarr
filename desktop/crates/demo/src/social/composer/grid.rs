use super::*;
use stellarr_client::images::emoji::Catalog;
use stellarr_ui::icons::draw as icon;
type Control = (Button, Rect, &'static str);

fn headings() -> [&'static str; 12] {
    [
        web!("emoji.server"),
        tr!(
            "Miny i emocje",
            "Smileys & emotion",
            "Smileys und Emotionen"
        ),
        tr!("Ludzie i ciało", "People & body", "Menschen und Körper"),
        tr!("Zwierzęta i natura", "Animals & nature", "Tiere und Natur"),
        tr!("Jedzenie i napoje", "Food & drink", "Essen und Trinken"),
        tr!("Aktywność", "Activities", "Aktivitäten"),
        tr!("Podróże i miejsca", "Travel & places", "Reisen und Orte"),
        tr!("Przedmioty", "Objects", "Objekte"),
        tr!("Symbole", "Symbols", "Symbole"),
        tr!("Flagi", "Flags", "Flaggen"),
        tr!("Wyniki", "Results", "Ergebnisse"),
        web!("emoji.recent"),
    ]
}

pub(super) struct Grid {
    area: Rect,
    pub(super) rect: Rect,
    body: Rect,
    search: Rect,
    foot: Rect,
    cols: usize,
    step: i32,
    cells: Vec<(usize, i32)>,
    sections: Vec<(usize, i32)>,
    /// The recents' cells stand after every other, each for the table's
    /// or the server's cell it repeats, so a cell is never in two places.
    first_recent: usize,
    recent: Vec<usize>,
    pub(super) buttons: Vec<Control>,
    offset: i32,
    max: i32,
    active: Option<usize>,
}
impl Grid {
    pub(super) fn new(p: &Panel, area: Rect) -> Self {
        let t = &p.extra;
        let phone = area.width < 560;
        let w = area
            .width
            .saturating_sub(if phone { 24 } else { 40 })
            .min(392);
        let h = area
            .height
            .saturating_sub(if phone { 24 } else { 80 })
            .min(438);
        let x = area.x + (area.width - w) as i32 - if phone { 12 } else { 20 };
        let y = area.y + (area.height - h) as i32 - if phone { 12 } else { 66 };
        let rect = Rect::new(x, y, w, h);
        let search = Rect::new(x + 10, y + 10, w.saturating_sub(20), 36);
        let foot = Rect::new(x, y + h as i32 - 42, w, 42);
        let body = Rect::new(x, y + 54, w, h.saturating_sub(96));
        let cols = match w {
            0..=335 => 5,
            336..=375 => 6,
            _ if phone => 6,
            _ => 9,
        };
        let cell = w.saturating_sub(56) / cols as u32;
        let step = cell.max(1) as i32;
        let mut sections = Vec::new();
        let mut cells = Vec::with_capacity(EMOJI.len() + t.emoji.len());
        let mut pos = 0;
        let mut section = |group: usize, items: &[usize]| {
            if items.is_empty() {
                return;
            }
            sections.push((group, pos));
            pos += 28;
            for (j, &i) in items.iter().enumerate() {
                cells.push((i, pos + (j / cols) as i32 * step))
            }
            pos += items.len().div_ceil(cols) as i32 * step + 8;
        };
        let first_recent = EMOJI.len() + t.emoji.len();
        let mut recent = vec![];
        if t.text.body.trim().is_empty() {
            // A recent the server since deleted drops out; two full rows at
            // most, never a ragged third.
            recent = t.recent.iter().filter_map(|v| t.cell_of(v)).collect();
            recent.truncate(cols * 2);
            let ids: Vec<usize> = (first_recent..first_recent + recent.len()).collect();
            section(RECENT, &ids);
            let mut ids = Vec::with_capacity(t.emoji.len() + 100);
            ids.extend(EMOJI.len()..EMOJI.len() + t.emoji.len());
            section(0, &ids);
            for g in 1..GROUPS.len() {
                ids.clear();
                ids.extend(
                    EMOJI
                        .iter()
                        .enumerate()
                        .filter(|(_, r)| r.3 == g)
                        .map(|(i, _)| i),
                );
                section(g, &ids);
            }
        } else {
            section(
                10,
                &t.items().into_iter().map(|(i, _)| i).collect::<Vec<_>>(),
            )
        }
        let max = (pos - body.height as i32).max(0);
        let offset = (t.scroll as i32).clamp(0, max);
        let mut buttons = vec![(Button::Input, search, "")];
        if !t.text.body.is_empty() {
            buttons.insert(
                0,
                (
                    Button::Cancel,
                    Rect::new(x + w as i32 - 44, y + 10, 34, 36),
                    "x",
                ),
            );
        }
        // The rail lists the sections there are, from the top.
        let rail: Vec<(usize, &'static str)> = (!recent.is_empty())
            .then_some((RECENT, RECENT_MARK))
            .into_iter()
            .chain(
                GROUPS
                    .iter()
                    .enumerate()
                    .filter(|&(g, _)| g != 0 || !t.emoji.is_empty())
                    .map(|(g, &glyph)| (g, glyph)),
            )
            .collect();
        let rail_step = (body.height / rail.len() as u32).clamp(1, 32);
        for (k, &(g, glyph)) in rail.iter().enumerate() {
            buttons.push((
                Button::Category(g),
                Rect::new(x + 4, body.y + k as i32 * rail_step as i32, 32, rail_step),
                glyph,
            ));
        }
        let mut col = 0;
        let mut last = None;
        for &(i, top) in &cells {
            if last != Some(top) {
                col = 0;
                last = Some(top)
            }
            let r = Rect::new(x + 48 + col * step, body.y + top - offset, cell, cell);
            col += 1;
            if let Some(clip) = r.intersection(body) {
                buttons.push((Button::Item(i), clip, ""));
            }
        }
        let active = p
            .hover
            .as_ref()
            .or(p.home.focus.as_ref())
            .and_then(|b| match b {
                Button::Item(i) => Some(*i),
                Button::Preview(code) => t
                    .emoji
                    .iter()
                    .position(|v| v == code)
                    .map(|i| i + EMOJI.len()),
                _ => None,
            })
            .or_else(|| {
                buttons.iter().find_map(|(b, _, _)| {
                    if let Button::Item(i) = b {
                        Some(*i)
                    } else {
                        None
                    }
                })
            });
        let shown = |i: usize| match i.checked_sub(first_recent) {
            Some(k) => recent.get(k).copied().unwrap_or(i),
            None => i,
        };
        if let Some(i) = active
            && let Some(code) = t.emoji.get(shown(i).wrapping_sub(EMOJI.len()))
        {
            buttons.push((Button::Preview(code.clone()), foot, "image"));
        }
        Self {
            area,
            rect,
            body,
            search,
            foot,
            cols,
            step,
            cells,
            sections,
            first_recent,
            recent,
            buttons,
            offset,
            max,
            active,
        }
    }
    /// The table's or the server's cell that cell `i` shows.
    pub(super) fn cell(&self, i: usize) -> usize {
        match i.checked_sub(self.first_recent) {
            Some(k) => self.recent.get(k).copied().unwrap_or(i),
            None => i,
        }
    }
    fn scroll(&self, p: &mut Panel, pos: i32) {
        p.extra.scroll = pos.clamp(0, self.max) as usize;
        p.hover = None;
        p.pressed = None;
        p.home.focus = None;
    }
    fn arrow(&self, p: &mut Panel, key: Key) -> bool {
        let selected = if let Some(Button::Item(i)) = p.home.focus {
            self.cells.iter().position(|(id, _)| *id == i)
        } else {
            None
        };
        let target = match (key, selected) {
            (Key::Down, None) => self.cells.partition_point(|(_, top)| *top < self.offset),
            (Key::Left, Some(i)) => i.saturating_sub(1),
            (Key::Right, Some(i)) => i + 1,
            (Key::Down, Some(i)) => i + self.cols,
            (Key::Up, Some(i)) if i < self.cols => {
                p.home.focus = None;
                return true;
            }
            (Key::Up, Some(i)) => i - self.cols,
            (Key::Home, Some(_)) => 0,
            (Key::End, Some(_)) => self.cells.len().saturating_sub(1),
            _ => return false,
        };
        if let Some(&(i, top)) = self.cells.get(target) {
            let offset = match key {
                Key::Home => 0,
                Key::End => self.max,
                _ => self
                    .offset
                    .min(top)
                    .max(top + self.step - self.body.height as i32),
            };
            self.scroll(p, offset);
            p.home.focus = Some(Button::Item(i));
        }
        true
    }
    pub(super) fn event(&self, p: &mut Panel, e: &Event) -> Option<Button> {
        match e {
            Event::Move(x, y) => {
                p.hover = self
                    .buttons
                    .iter()
                    .find(|(_, r, _)| r.contains(*x, *y))
                    .map(|(b, _, _)| b.clone());
                if !self.rect.contains(*x, *y) {
                    p.hover = Some(Button::Back)
                }
                p.home.focus = None;
            }
            Event::Down => p.pressed = p.hover.clone(),
            Event::Up => return p.pressed.take().filter(|b| p.hover.as_ref() == Some(b)),
            Event::Key(Key::Escape) => return Some(Button::Back),
            Event::Tab { reverse } => {
                let at = self
                    .buttons
                    .iter()
                    .position(|(b, ..)| Some(b) == p.home.focus.as_ref());
                let n = self.buttons.len();
                let i = if *reverse {
                    (at.unwrap_or(0) + n - 1) % n
                } else {
                    at.map_or(0, |i| (i + 1) % n)
                };
                p.home.focus = Some(self.buttons[i].0.clone());
                p.hover = None;
            }
            Event::Key(Key::Enter | Key::Submit) => {
                return match &p.home.focus {
                    Some(Button::Input) | None => self
                        .buttons
                        .iter()
                        .find(|(b, ..)| matches!(b, Button::Item(_)))
                        .map(|(b, ..)| b.clone()),
                    b => b.clone(),
                };
            }
            Event::Key(key) if self.arrow(p, *key) => {}
            Event::Key(key) => {
                p.extra.text.edit(*key);
                self.scroll(p, 0)
            }
            Event::Text(text) => {
                p.extra.text.insert(&text.replace(['\n', '\r'], " "));
                self.scroll(p, 0)
            }
            Event::Scroll(delta) => {
                let to = i64::from(self.offset).saturating_add(*delta);
                self.scroll(p, to.clamp(0, self.max.into()) as i32)
            }
            Event::Blur | Event::Leave => {
                p.pressed = None;
                p.hover = None
            }
            _ => {}
        }
        None
    }
    pub(super) fn category(&self, p: &mut Panel, g: usize) {
        p.extra.text = Draft::default();
        let sections =
            if self.sections.first().is_some_and(|(i, _)| *i == 10) || self.sections.is_empty() {
                // Rebuild after clearing a search to recover the category offsets.
                Self::new(p, self.area).sections
            } else {
                self.sections.clone()
            };
        p.extra.scroll = sections
            .iter()
            .find(|(i, _)| *i == g)
            .map_or(0, |(_, n)| *n as usize);
        p.hover = None;
        p.home.focus = None;
    }
    pub(super) fn draw(&self, s: &mut Surface, p: &Panel, icons: &Catalog) {
        let t = &p.extra;
        let r = self.rect;
        let end = r.x + r.width as i32;
        let hot = |b: &Button| p.hover.as_ref() == Some(b) || p.home.focus.as_ref() == Some(b);
        s.rounded(r, 15, PANEL);
        s.border(r, 15, 1, LINE);
        let f = self.search;
        s.rounded(f, 8, FIELD);
        s.border(f, 8, 1, if p.home.focus.is_none() { LILAC } else { LINE });
        icon(s, "search", f.x + 9, f.y + 10, 16, BODY);
        let x = f.x + 32;
        let y = f.y + in_input(14, f.height);
        let area = Rect::new(x, f.y, f.width.saturating_sub(66), f.height);
        s.with_clip(area, |s| {
            let caret = caret_x(&t.text.body, 14, t.text.caret);
            let start = x - caret.saturating_sub(area.width.saturating_sub(2)) as i32;
            if t.text.body.is_empty() {
                draw(s, x, y, web!("emoji.search"), 14, DIM)
            }
            draw(s, start, y, &t.text.body, 14, INK);
            if p.home.focus.is_none() || hot(&Button::Input) {
                s.fill(Rect::new(start + caret as i32, y, 1, 18), INK)
            }
        });
        if !t.text.body.is_empty() {
            icon(s, "x", end - 35, f.y + 10, 16, BODY);
        }
        let body = self.body;
        let glyph = |s: &mut Surface, i: usize, x: i32, y: i32| {
            let i = self.cell(i);
            if let Some(row) = EMOJI.get(i) {
                draw(s, x - width(row.0, 20) as i32 / 2, y - 13, row.0, 20, INK);
            } else if let Some(name) = t.emoji.get(i - EMOJI.len())
                && !images::draw_emoji(s, icons, name, Rect::new(x - 12, y - 12, 24, 24))
            {
                label(s, x - 15, y - 8, x + 15, name, 12, BODY)
            }
        };
        s.with_clip(body, |s| {
            s.fill(Rect::new(r.x + 40, body.y, 1, body.height), LINE);
            for (b, rect, text) in &self.buttons {
                if let Button::Category(_) = b {
                    if hot(b) {
                        s.rounded(*rect, 7, LINE)
                    }
                    s.with_clip(*rect, |s| {
                        draw(
                            s,
                            rect.x + 16 - width(text, 18) as i32 / 2,
                            rect.y + rect.height as i32 / 2 - 12,
                            text,
                            18,
                            INK,
                        )
                    });
                }
            }
            for &(g, top) in &self.sections {
                let y = body.y + top - self.offset;
                if y + 26 >= body.y && y < body.y + body.height as i32 {
                    label(
                        s,
                        r.x + 49,
                        y + 7,
                        end - 8,
                        &headings()[g].to_uppercase(),
                        12,
                        DIM,
                    );
                }
            }
            if self.cells.is_empty() {
                label(
                    s,
                    r.x + 48,
                    body.y + 25,
                    end - 8,
                    tr!("Brak wyników", "No results", "Keine Ergebnisse"),
                    14,
                    BODY,
                )
            }
            if self.max > 0 {
                let track = body.height as i32;
                let thumb = (track * track / (self.max + track)).max(16).min(track);
                let top = (i64::from(track - thumb) * i64::from(self.offset) / i64::from(self.max))
                    as i32;
                s.rounded(Rect::new(end - 5, body.y + top, 3, thumb as u32), 1, DIM);
            }
            let mut col = 0;
            let mut last = None;
            for &(i, top) in &self.cells {
                if last != Some(top) {
                    col = 0;
                    last = Some(top)
                }
                let x = r.x + 48 + col * self.step;
                col += 1;
                let y = body.y + top - self.offset;
                if y + self.step <= body.y || y >= body.y + body.height as i32 {
                    continue;
                }
                if self.active == Some(i) {
                    let tile = Rect::new(x, y, self.step as u32, self.step as u32);
                    s.rounded(tile, 7, FIELD);
                    s.border(tile, 7, 1, LILAC);
                }
                glyph(s, i, x + self.step / 2, y + self.step / 2);
            }
        });
        let y = self.foot.y;
        s.fill(Rect::new(r.x, y, r.width, 1), LINE);
        if let Some(i) = self.active {
            glyph(s, i, r.x + 24, y + 21);
            let i = self.cell(i);
            let code = EMOJI
                .get(i)
                .map(|row| format!(":{}:", row.1))
                .or_else(|| t.emoji.get(i - EMOJI.len()).cloned())
                .unwrap_or_default();
            let line = y + 1 + centred(14, 41);
            if i >= EMOJI.len() {
                let tag = tr!("z serwera", "server", "Server");
                let right = end - width(tag, 12) as i32 - 14;
                label(s, right, y + 1 + centred(12, 41), end - 4, tag, 12, DIM);
                label(s, r.x + 46, line, right - 4, &code, 14, INK)
            } else {
                label(s, r.x + 46, line, end - 12, &code, 14, INK)
            }
        }
    }
}

#[test]
fn emoji_anchoring_search_scroll_and_keyboard() {
    for (w, cols) in [(320, 5), (414, 6), (820, 9)] {
        let r = Rect::new(66, 52, w, 648);
        let mut picker = EmojiPicker::default();
        picker.server(vec![":sun:".into(), ":leaf:".into()]);
        picker.open();
        let grid = Grid::new(&picker.panel, r);
        assert_eq!(grid.cols, cols);
        assert_eq!(r.intersection(grid.rect), Some(grid.rect));
        assert!(grid.max > 0);
        let target = grid
            .buttons
            .iter()
            .find(|(b, ..)| *b == Button::Item(EMOJI.len() + 1))
            .unwrap()
            .1;
        picker.event(&Event::Move(target.x + 4, target.y + 4), r);
        assert_eq!(Grid::new(&picker.panel, r).active, Some(EMOJI.len() + 1));
        picker.event(&Event::Down, r);
        picker.refresh(vec![":cat:".into()]);
        assert!(picker.event(&Event::Up, r).is_none());
        picker.event(&Event::Scroll(52), r);
        assert!(Grid::new(&picker.panel, r).offset > 0);
        picker.event(&Event::Text("missing_name".into()), r);
        assert!(Grid::new(&picker.panel, r).cells.is_empty());
        let category = Grid::new(&picker.panel, r)
            .buttons
            .iter()
            .find(|(b, ..)| *b == Button::Category(4))
            .unwrap()
            .1;
        picker.event(&Event::Move(category.x + 2, category.y + 2), r);
        picker.event(&Event::Down, r);
        picker.event(&Event::Up, r);
        let grid = Grid::new(&picker.panel, r);
        assert_eq!(grid.offset, grid.sections[4].1);
        picker.event(&Event::Key(Key::Down), r);
        picker.event(&Event::Key(Key::End), r);
        assert_eq!(Grid::new(&picker.panel, r).offset, grid.max);
        assert_eq!(
            picker.event(&Event::Key(Key::Enter), r).as_deref(),
            Some(EMOJI.last().unwrap().0)
        );
        picker.open();
        picker.event(&Event::Move(0, 0), r);
        picker.event(&Event::Down, r);
        picker.event(&Event::Up, r);
        assert!(!picker.is_open());
    }
}

#[test]
fn recents_come_first_in_two_rows_and_lead_to_their_own_emoji() {
    let r = Rect::new(66, 52, 820, 648);
    let mut picker = EmojiPicker::default();
    picker.server(vec![":sun:".into()]);
    // A server emoji since deleted drops out; a heart without the emoji
    // presentation mark is still the table's heart.
    let list: Vec<String> = [":sun:", "😀", ":gone:", "❤"].map(String::from).into();
    picker.recent(&list);
    picker.open();
    let grid = Grid::new(&picker.panel, r);
    assert_eq!(grid.sections[0], (RECENT, 0));
    let heart = EMOJI.iter().position(|e| e.0 == "❤️").unwrap();
    let shown: Vec<usize> = grid.cells[..3].iter().map(|&(i, _)| grid.cell(i)).collect();
    assert_eq!(shown, [EMOJI.len(), 0, heart]);
    // The section after it starts the server's own, so nothing repeats
    // inside one section, and each cell is one place.
    assert_eq!(grid.sections[1].0, 0);
    let mut ids: Vec<usize> = grid.cells.iter().map(|c| c.0).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), grid.cells.len());
    // The rail leads with its mark.
    let rail: Vec<_> = grid
        .buttons
        .iter()
        .filter(|(b, ..)| matches!(b, Button::Category(_)))
        .collect();
    assert!(rail[0].0 == Button::Category(RECENT) && rail[0].2 == RECENT_MARK);
    assert!(rail[1].0 == Button::Category(0));
    // Enter takes the first recent, the server's sun.
    assert_eq!(
        picker.event(&Event::Key(Key::Enter), r).as_deref(),
        Some(":sun:")
    );
    // Two full rows at most.
    let many: Vec<String> = EMOJI.iter().take(40).map(|e| e.0.to_owned()).collect();
    picker.recent(&many);
    picker.open();
    let grid = Grid::new(&picker.panel, r);
    let first_server = grid
        .cells
        .iter()
        .position(|&(i, _)| i == EMOJI.len())
        .unwrap();
    assert_eq!(first_server, grid.cols * 2);
    // A search shows only its results, and no recents.
    picker.event(&Event::Text("sun".into()), r);
    let grid = Grid::new(&picker.panel, r);
    assert!(grid.sections.iter().all(|(g, _)| *g != RECENT));
    // None yet: no section and no mark.
    let mut picker = EmojiPicker::default();
    picker.open();
    let grid = Grid::new(&picker.panel, r);
    assert_ne!(grid.sections[0].0, RECENT);
    assert!(
        grid.buttons
            .iter()
            .all(|(b, ..)| *b != Button::Category(RECENT))
    );
}

#[test]
fn emoji_thread_picker_keeps_the_channel_draft() {
    for w in [320, 1280] {
        let mut c =
            ChatScene::connected(w, 700, "Home".into(), "Me".into(), vec!["general".into()]);
        c.event(Event::Text("channel".into()), 0);
        c.open_read_thread(0, "root", false);
        c.emoji.open();
        c.channel_emoji(&[":sun:".into()]);
        c.event(Event::Key(Key::Enter), 0);
        assert_eq!(c.thread_editor().unwrap().1.unwrap().body, ":sun:");
        assert_eq!(c.room().draft.body, "channel");
    }
}
#[test]
#[ignore = "picker layout and command timing"]
fn emoji_grid_bench() {
    let mut picker = EmojiPicker::default();
    picker.server(vec![":sun:".into()]);
    picker.open();
    let icons = Catalog::new();
    for w in [320, 820] {
        let area = Rect::new(0, 0, w, 648);
        let mut s = Surface::recorder(w, 648);
        let mut samples = vec![];
        for i in 0..110 {
            s.reset();
            let start = std::time::Instant::now();
            picker.draw(&mut s, area, &icons);
            std::hint::black_box(s.commands());
            if i >= 10 {
                samples.push(start.elapsed().as_micros())
            }
        }
        samples.sort_unstable();
        println!("picker {w} p50={} p95={} us", samples[49], samples[94]);
    }
}
